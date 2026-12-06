//! Serial port connection (requires the `serial` feature).

use std::fmt;
use std::io::{ErrorKind, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serialport::SerialPort;

use super::helpers::{call_guarded, join_thread};
use super::{format_hex, Connection, ConnectionEvents};

const RECEIVER_TIMEOUT: Duration = Duration::from_millis(500);

struct Shared {
    port_name: String,
    speed: u32,
    events: ConnectionEvents,
    enabled: AtomicBool,
    connected: AtomicBool,
    stop_receiver: AtomicBool,
    port: Mutex<Option<Box<dyn SerialPort>>>,
    receiver_thread: Mutex<Option<JoinHandle<()>>>,
}

/// Connection using a serial port.
pub struct SerialConnection {
    shared: Arc<Shared>,
}

impl SerialConnection {
    /// Create a serial connection.
    pub fn new(port: impl Into<String>, speed: u32) -> Self {
        Self {
            shared: Arc::new(Shared {
                port_name: port.into(),
                speed,
                events: ConnectionEvents::default(),
                enabled: AtomicBool::new(false),
                connected: AtomicBool::new(false),
                stop_receiver: AtomicBool::new(false),
                port: Mutex::new(None),
                receiver_thread: Mutex::new(None),
            }),
        }
    }
}

impl fmt::Display for SerialConnection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Serial connection to {}@{}",
            self.shared.port_name, self.shared.speed
        )
    }
}

impl fmt::Debug for SerialConnection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

impl Shared {
    fn receiver_thread(self: Arc<Self>, mut reader: Box<dyn SerialPort>) {
        let mut buffer = [0u8; 1024];

        while !self.stop_receiver.load(Ordering::SeqCst) {
            match reader.read(&mut buffer) {
                Ok(0) => {}
                Ok(count) => {
                    let data = &buffer[..count];
                    log::debug!(target: "secsgem::bytestream", "< {}", format_hex(data));
                    call_guarded("on_data", || self.events.data.call(data));
                }
                Err(err)
                    if matches!(
                        err.kind(),
                        ErrorKind::TimedOut | ErrorKind::WouldBlock | ErrorKind::Interrupted
                    ) => {}
                Err(err) => {
                    log::error!(target: "secsgem::connection", "serial receive failed: {err}");
                    break;
                }
            }
        }

        call_guarded("on_disconnecting", || self.events.disconnecting.call(&()));
        *self.port.lock().expect("port lock") = None;
        drop(reader);
        call_guarded("on_disconnected", || self.events.disconnected.call(&()));

        self.connected.store(false, Ordering::SeqCst);
        self.stop_receiver.store(false, Ordering::SeqCst);
    }
}

impl Connection for SerialConnection {
    fn enable(&self) {
        if self.shared.enabled.swap(true, Ordering::SeqCst) {
            return;
        }

        let port = match serialport::new(&self.shared.port_name, self.shared.speed)
            .timeout(RECEIVER_TIMEOUT)
            .open()
        {
            Ok(port) => port,
            Err(err) => {
                log::error!(target: "secsgem::connection", "opening {} failed: {err}", self.shared.port_name);
                self.shared.enabled.store(false, Ordering::SeqCst);
                return;
            }
        };

        let reader = match port.try_clone() {
            Ok(reader) => reader,
            Err(err) => {
                log::error!(target: "secsgem::connection", "cloning {} failed: {err}", self.shared.port_name);
                self.shared.enabled.store(false, Ordering::SeqCst);
                return;
            }
        };

        *self.shared.port.lock().expect("port lock") = Some(port);
        self.shared.connected.store(true, Ordering::SeqCst);
        self.shared.stop_receiver.store(false, Ordering::SeqCst);

        // notify before receiving, so the protocol is in the connected state when the first
        // data from the remote arrives
        call_guarded("on_connected", || self.shared.events.connected.call(&()));

        let shared = self.shared.clone();
        let name = format!(
            "secsgem_secsIConnection_receiver_{}@{}",
            self.shared.port_name, self.shared.speed
        );
        match thread::Builder::new()
            .name(name)
            .spawn(move || shared.receiver_thread(reader))
        {
            Ok(handle) => {
                *self.shared.receiver_thread.lock().expect("receiver lock") = Some(handle)
            }
            Err(err) => {
                log::error!(target: "secsgem::connection", "failed to start receiver thread: {err}");
                call_guarded("on_disconnecting", || {
                    self.shared.events.disconnecting.call(&())
                });
                self.shared.connected.store(false, Ordering::SeqCst);
                *self.shared.port.lock().expect("port lock") = None;
                call_guarded("on_disconnected", || {
                    self.shared.events.disconnected.call(&())
                });
            }
        }
    }

    fn disable(&self) {
        if !self.shared.enabled.swap(false, Ordering::SeqCst) {
            return;
        }

        self.shared.stop_receiver.store(true, Ordering::SeqCst);
        let handle = self
            .shared
            .receiver_thread
            .lock()
            .expect("receiver lock")
            .take();
        if let Some(handle) = handle {
            join_thread(handle);
        }
    }

    fn send_data(&self, data: &[u8]) -> bool {
        let mut guard = self.shared.port.lock().expect("port lock");
        let Some(port) = guard.as_mut() else {
            return false;
        };

        log::debug!(target: "secsgem::bytestream", "> {}", format_hex(data));
        match port.write_all(data).and_then(|()| port.flush()) {
            Ok(()) => true,
            Err(err) => {
                log::error!(target: "secsgem::connection", "serial send failed: {err}");
                false
            }
        }
    }

    fn connected(&self) -> bool {
        self.shared.connected.load(Ordering::SeqCst)
    }

    fn disconnecting(&self) -> bool {
        false
    }

    fn events(&self) -> &ConnectionEvents {
        &self.shared.events
    }
}

impl Drop for SerialConnection {
    fn drop(&mut self) {
        self.disable();
    }
}
