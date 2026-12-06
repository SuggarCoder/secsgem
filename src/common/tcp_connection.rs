//! TCP client and server connections.

use std::fmt;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use super::helpers::{call_guarded, join_thread};
use super::{format_hex, Connection, ConnectionEvents};

/// Timeout for blocking socket operations, used to check for stop requests.
const SELECT_TIMEOUT: Duration = Duration::from_millis(500);

/// Connect mode of a TCP connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TcpMode {
    /// Connect to a remote server.
    Client,
    /// Wait for an incoming connection.
    Server,
}

/// Endpoint configuration of a TCP connection.
#[derive(Clone, Debug, PartialEq)]
pub struct TcpEndpoint {
    /// remote (client) or local (server) address
    pub address: String,
    /// remote (client) or local (server) port
    pub port: u16,
    /// time in seconds to wait between connection attempts (T5)
    pub reconnect_timeout: f64,
    /// description used for log messages and thread names
    pub description: String,
}

impl TcpEndpoint {
    /// Create an endpoint configuration.
    pub fn new(
        address: impl Into<String>,
        port: u16,
        reconnect_timeout: f64,
        description: impl Into<String>,
    ) -> Self {
        Self {
            address: address.into(),
            port,
            reconnect_timeout,
            description: description.into(),
        }
    }
}

struct Shared {
    mode: TcpMode,
    endpoint: TcpEndpoint,
    events: ConnectionEvents,

    enabled: AtomicBool,
    connected: AtomicBool,
    disconnecting: AtomicBool,
    first_connection: AtomicBool,

    stream: Mutex<Option<TcpStream>>,

    stop_receiver: AtomicBool,
    receiver_thread: Mutex<Option<JoinHandle<()>>>,

    stop_connect: AtomicBool,
    connect_thread: Mutex<Option<JoinHandle<()>>>,
}

/// TCP connection, either as client (connecting to a remote) or server (waiting for one incoming
/// connection). After the connection was separated, a new connection is established automatically
/// while the connection is enabled.
pub struct TcpConnection {
    shared: Arc<Shared>,
}

impl fmt::Debug for TcpConnection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

impl fmt::Display for TcpConnection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} connection to {}:{}",
            self.shared.endpoint.description,
            self.shared.endpoint.address,
            self.shared.endpoint.port
        )
    }
}

impl TcpConnection {
    /// Create a connection with a mode.
    pub fn new(mode: TcpMode, endpoint: TcpEndpoint) -> Self {
        Self {
            shared: Arc::new(Shared {
                mode,
                endpoint,
                events: ConnectionEvents::default(),
                enabled: AtomicBool::new(false),
                connected: AtomicBool::new(false),
                disconnecting: AtomicBool::new(false),
                first_connection: AtomicBool::new(true),
                stream: Mutex::new(None),
                stop_receiver: AtomicBool::new(false),
                receiver_thread: Mutex::new(None),
                stop_connect: AtomicBool::new(false),
                connect_thread: Mutex::new(None),
            }),
        }
    }

    /// Create a client connection.
    pub fn client(endpoint: TcpEndpoint) -> Self {
        Self::new(TcpMode::Client, endpoint)
    }

    /// Create a server connection.
    pub fn server(endpoint: TcpEndpoint) -> Self {
        Self::new(TcpMode::Server, endpoint)
    }

    /// Mode of the connection.
    pub fn mode(&self) -> TcpMode {
        self.shared.mode
    }
}

impl Shared {
    fn start_connect_thread(self: &Arc<Self>) {
        let shared = self.clone();
        let name = format!(
            "secsgem_tcpConnection_connect_{}:{}",
            self.endpoint.address, self.endpoint.port
        );
        let spawned = thread::Builder::new()
            .name(name)
            .spawn(move || match shared.mode {
                TcpMode::Client => shared.client_thread(),
                TcpMode::Server => shared.server_thread(),
            });

        match spawned {
            Ok(handle) => *self.connect_thread.lock().expect("connect thread lock") = Some(handle),
            Err(err) => log::error!("failed to start connection thread: {err}"),
        }
    }

    /// Wait for the timeout. Returns false if the connect thread should stop.
    fn idle(&self, timeout: f64) -> bool {
        let iterations = (timeout.max(0.0) as u64) * 5;
        for _ in 0..iterations {
            thread::sleep(Duration::from_millis(200));
            if self.stop_connect.load(Ordering::SeqCst) || !self.enabled.load(Ordering::SeqCst) {
                return false;
            }
        }
        !self.stop_connect.load(Ordering::SeqCst)
    }

    fn client_thread(self: &Arc<Self>) {
        if !self.first_connection.swap(false, Ordering::SeqCst)
            && !self.idle(self.endpoint.reconnect_timeout)
        {
            return;
        }

        loop {
            if self.stop_connect.load(Ordering::SeqCst) || !self.enabled.load(Ordering::SeqCst) {
                return;
            }
            if self.connect() {
                return;
            }
            if !self.idle(self.endpoint.reconnect_timeout) {
                return;
            }
        }
    }

    fn connect(self: &Arc<Self>) -> bool {
        log::debug!(
            target: "secsgem::connection",
            "connecting to {}:{}",
            self.endpoint.address,
            self.endpoint.port
        );

        let addresses = match (self.endpoint.address.as_str(), self.endpoint.port).to_socket_addrs()
        {
            Ok(addresses) => addresses.collect::<Vec<_>>(),
            Err(err) => {
                log::debug!(target: "secsgem::connection", "resolving {} failed: {err}", self.endpoint.address);
                return false;
            }
        };

        let timeout = Duration::from_secs_f64(self.endpoint.reconnect_timeout.max(1.0));
        for address in addresses {
            if let Ok(stream) = TcpStream::connect_timeout(&address, timeout) {
                return self.established(stream);
            }
        }

        log::debug!(
            target: "secsgem::connection",
            "connecting to {}:{} failed",
            self.endpoint.address,
            self.endpoint.port
        );
        false
    }

    fn server_thread(self: &Arc<Self>) {
        loop {
            if self.stop_connect.load(Ordering::SeqCst) || !self.enabled.load(Ordering::SeqCst) {
                self.stop_connect.store(false, Ordering::SeqCst);
                return;
            }

            let listener =
                match TcpListener::bind((self.endpoint.address.as_str(), self.endpoint.port)) {
                    Ok(listener) => listener,
                    Err(err) => {
                        log::error!(
                            target: "secsgem::connection",
                            "binding {}:{} failed: {err}",
                            self.endpoint.address,
                            self.endpoint.port
                        );
                        if !self.idle(self.endpoint.reconnect_timeout) {
                            self.stop_connect.store(false, Ordering::SeqCst);
                            return;
                        }
                        continue;
                    }
                };

            if let Err(err) = listener.set_nonblocking(true) {
                log::error!(target: "secsgem::connection", "failed to set listener non blocking: {err}");
            }

            while !self.stop_connect.load(Ordering::SeqCst) && self.enabled.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        drop(listener);
                        if let Err(err) = stream.set_nonblocking(false) {
                            log::error!(target: "secsgem::connection", "failed to set stream blocking: {err}");
                        }
                        self.established(stream);
                        return;
                    }
                    Err(err) if err.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(100))
                    }
                    Err(err) => {
                        log::debug!(target: "secsgem::connection", "accept failed: {err}");
                        thread::sleep(Duration::from_millis(100));
                    }
                }
            }

            self.stop_connect.store(false, Ordering::SeqCst);
            return;
        }
    }

    fn established(self: &Arc<Self>, stream: TcpStream) -> bool {
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(SELECT_TIMEOUT));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));

        let reader = match stream.try_clone() {
            Ok(reader) => reader,
            Err(err) => {
                log::error!(target: "secsgem::connection", "failed to clone stream: {err}");
                return false;
            }
        };

        *self.stream.lock().expect("stream lock") = Some(stream);
        self.connected.store(true, Ordering::SeqCst);
        self.stop_receiver.store(false, Ordering::SeqCst);

        // notify before receiving, so the protocol is in the connected state when the first
        // data from the remote arrives
        call_guarded("on_connected", || self.events.connected.call(&()));

        let shared = self.clone();
        let name = format!(
            "secsgem_tcpConnection_receiver_{}:{}",
            self.endpoint.address, self.endpoint.port
        );
        match thread::Builder::new()
            .name(name)
            .spawn(move || shared.receiver_thread(reader))
        {
            Ok(handle) => *self.receiver_thread.lock().expect("receiver lock") = Some(handle),
            Err(err) => {
                log::error!(target: "secsgem::connection", "failed to start receiver thread: {err}");
                call_guarded("on_disconnecting", || self.events.disconnecting.call(&()));
                self.connected.store(false, Ordering::SeqCst);
                *self.stream.lock().expect("stream lock") = None;
                call_guarded("on_disconnected", || self.events.disconnected.call(&()));
                return false;
            }
        }

        true
    }

    fn receiver_thread(self: Arc<Self>, mut reader: TcpStream) {
        let mut buffer = [0u8; 4096];

        while !self.stop_receiver.load(Ordering::SeqCst) {
            if self.disconnecting.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(200));
                continue;
            }

            match reader.read(&mut buffer) {
                Ok(0) => {
                    self.connected.store(false, Ordering::SeqCst);
                    break;
                }
                Ok(count) => {
                    let data = &buffer[..count];
                    log::debug!(target: "secsgem::bytestream", "< {}", format_hex(data));
                    call_guarded("on_data", || self.events.data.call(data));
                }
                Err(err)
                    if matches!(
                        err.kind(),
                        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                    ) => {}
                Err(err) => {
                    log::debug!(target: "secsgem::connection", "receive failed: {err}");
                    break;
                }
            }
        }

        call_guarded("on_disconnecting", || self.events.disconnecting.call(&()));

        if let Some(stream) = self.stream.lock().expect("stream lock").take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        let _ = reader.shutdown(Shutdown::Both);

        self.connected.store(false, Ordering::SeqCst);

        call_guarded("on_disconnected", || self.events.disconnected.call(&()));

        self.stop_receiver.store(false, Ordering::SeqCst);

        if self.enabled.load(Ordering::SeqCst) {
            self.start_connect_thread();
        }
    }

    fn disconnect(&self) {
        let handle = self.receiver_thread.lock().expect("receiver lock").take();
        let Some(handle) = handle else {
            return;
        };

        self.disconnecting.store(true, Ordering::SeqCst);
        self.stop_receiver.store(true, Ordering::SeqCst);
        join_thread(handle);
        self.disconnecting.store(false, Ordering::SeqCst);
    }
}

impl Connection for TcpConnection {
    fn enable(&self) {
        if self.shared.enabled.swap(true, Ordering::SeqCst) {
            return;
        }

        self.shared.first_connection.store(true, Ordering::SeqCst);
        self.shared.stop_connect.store(false, Ordering::SeqCst);
        self.shared.start_connect_thread();
    }

    fn disable(&self) {
        if !self.shared.enabled.swap(false, Ordering::SeqCst) {
            return;
        }

        self.shared.stop_connect.store(true, Ordering::SeqCst);
        let handle = self
            .shared
            .connect_thread
            .lock()
            .expect("connect thread lock")
            .take();
        if let Some(handle) = handle {
            join_thread(handle);
        }
        self.shared.stop_connect.store(false, Ordering::SeqCst);

        self.shared.disconnect();
    }

    fn send_data(&self, data: &[u8]) -> bool {
        let mut guard = self.shared.stream.lock().expect("stream lock");
        let Some(stream) = guard.as_mut() else {
            return false;
        };

        match stream.write_all(data) {
            Ok(()) => {
                log::debug!(target: "secsgem::bytestream", "> {}", format_hex(data));
                true
            }
            Err(err) => {
                log::debug!(target: "secsgem::connection", "send failed: {err}");
                false
            }
        }
    }

    fn connected(&self) -> bool {
        self.shared.connected.load(Ordering::SeqCst)
    }

    fn disconnecting(&self) -> bool {
        self.shared.disconnecting.load(Ordering::SeqCst)
    }

    fn events(&self) -> &ConnectionEvents {
        &self.shared.events
    }
}

impl Drop for TcpConnection {
    fn drop(&mut self) {
        self.disable();
    }
}
