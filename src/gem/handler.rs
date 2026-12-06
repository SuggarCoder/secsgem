//! GEM handler base, shared by host and equipment handlers.

use std::fmt;
use std::ops::Deref;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

use super::process_programs::ppbody_value;
use super::{CommunicationState, CommunicationStateMachine};
use crate::common::worker::Worker;
use crate::common::{EventData, Message, Settings};
use crate::secs::{SecsHandler, StreamFunction, Value};
use crate::{vdict, vlist, Result};

/// Callback returning the COMMACK for a received S1F13.
pub type CommackCallback = Arc<dyn Fn() -> u8 + Send + Sync>;

/// GEM handler with the communication state model.
///
/// Received messages are only dispatched to the stream/function callbacks while the communication
/// state is COMMUNICATING.
pub struct GemHandler {
    secs: Arc<SecsHandler>,
    weak: Weak<GemHandler>,
    is_host: bool,
    mdln: Mutex<String>,
    softrev: Mutex<String>,
    communication_state: CommunicationStateMachine,
    report_id_counter: AtomicI64,
    communicating: (Mutex<()>, Condvar),
    commack: Mutex<CommackCallback>,
    /// the protocol link is up (HSMS selected)
    link_up: AtomicBool,
    /// incremented when the connection is closed, identifies the current connection
    connection_number: AtomicU64,
}

impl fmt::Debug for GemHandler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GemHandler {:?}", self.serialize_data())
    }
}

impl Deref for GemHandler {
    type Target = SecsHandler;

    fn deref(&self) -> &Self::Target {
        &self.secs
    }
}

impl GemHandler {
    /// Create a GEM handler. `is_host` selects host or equipment behaviour.
    pub fn new(settings: Arc<dyn Settings>, is_host: bool) -> Arc<Self> {
        let secs = SecsHandler::detached(settings.clone());

        let handler = Arc::new_cyclic(|weak| Self {
            secs,
            weak: weak.clone(),
            is_host,
            mdln: Mutex::new("secsgem".to_string()),
            softrev: Mutex::new("0.3.0".to_string()),
            communication_state: CommunicationStateMachine::new(settings),
            report_id_counter: AtomicI64::new(1000),
            communicating: (Mutex::new(()), Condvar::new()),
            commack: Mutex::new(Arc::new(|| 0)),
            link_up: AtomicBool::new(false),
            connection_number: AtomicU64::new(0),
        });

        let weak = handler.weak.clone();
        handler.events().register("communicating", move |_| {
            if let Some(handler) = weak.upgrade() {
                handler.link_up.store(true, Ordering::SeqCst);
                if let Err(err) = handler.communication_state.select() {
                    log::warn!("{err}");
                }
            }
        });

        let weak = handler.weak.clone();
        // handle messages on a separate thread, so slow callbacks don't block the protocol
        // dispatcher (which also delivers responses and handles linktest/control messages)
        let worker = Worker::new(
            handler.settings().generate_thread_name("message_handler"),
            move |message: Message| {
                if let Some(handler) = weak.upgrade() {
                    handler.on_message_received(&message);
                }
            },
        );
        handler.events().register("message_received", move |data| {
            if let Some(message) = data.message() {
                worker.push(message.clone());
            }
        });

        let weak = handler.weak.clone();
        handler.events().register("disconnected", move |_| {
            if let Some(handler) = weak.upgrade() {
                handler.on_connection_closed();
            }
        });

        let weak = handler.weak.clone();
        handler
            .communication_state
            .on_enter(CommunicationState::WaitCra, move |_| {
                if let Some(handler) = weak.upgrade() {
                    handler.on_state_wait_cra();
                }
            });

        let weak = handler.weak.clone();
        handler
            .communication_state
            .on_enter(CommunicationState::Communicating, move |_| {
                if let Some(handler) = weak.upgrade() {
                    handler.on_state_communicating();
                }
            });

        let weak = handler.weak.clone();
        handler
            .secs
            .register_default(1, 1, move |_, _| match weak.upgrade() {
                Some(handler) => handler.on_s01f01().map(Some),
                None => Ok(None),
            });

        let weak = handler.weak.clone();
        handler
            .secs
            .register_default(1, 13, move |_, _| match weak.upgrade() {
                Some(handler) => handler.s1f14_response().map(Some),
                None => Ok(None),
            });

        handler
    }

    /// The underlying SECS handler.
    pub fn secs(&self) -> &Arc<SecsHandler> {
        &self.secs
    }

    /// Check if this is a host handler.
    pub fn is_host(&self) -> bool {
        self.is_host
    }

    /// The communication state machine.
    pub fn communication_state(&self) -> &CommunicationStateMachine {
        &self.communication_state
    }

    /// Model number reported in S1F2/S1F13/S1F14 (default: "secsgem").
    pub fn mdln(&self) -> String {
        self.mdln.lock().expect("mdln lock").clone()
    }

    /// Set the model number.
    pub fn set_mdln(&self, value: impl Into<String>) {
        *self.mdln.lock().expect("mdln lock") = value.into();
    }

    /// Software revision reported in S1F2/S1F13/S1F14 (default: "0.3.0").
    pub fn softrev(&self) -> String {
        self.softrev.lock().expect("softrev lock").clone()
    }

    /// Set the software revision.
    pub fn set_softrev(&self, value: impl Into<String>) {
        *self.softrev.lock().expect("softrev lock") = value.into();
    }

    /// Set the callback deciding the COMMACK for a received S1F13 (default: accepted).
    pub fn set_commack_callback(&self, callback: impl Fn() -> u8 + Send + Sync + 'static) {
        *self.commack.lock().expect("commack lock") = Arc::new(callback);
    }

    pub(crate) fn next_report_id(&self) -> i64 {
        self.report_id_counter.fetch_add(1, Ordering::SeqCst)
    }

    /// Data for serialization/debugging.
    pub fn serialize_data(&self) -> Vec<(&'static str, String)> {
        let mut data = self.protocol().serialize_data();
        data.push((
            "communicationState",
            self.communication_state.current_name().to_string(),
        ));
        data.push((
            "commDelayTimeout",
            self.settings()
                .common()
                .establish_communication_timeout()
                .to_string(),
        ));
        data.push((
            "reportIDCounter",
            self.report_id_counter.load(Ordering::SeqCst).to_string(),
        ));
        data
    }

    /// Enable the handler (communication state and connection).
    pub fn enable(&self) {
        if let Err(err) = self.communication_state.enable() {
            log::warn!("{err}");
        }
        self.protocol().enable();
        log::info!("Connection enabled");
    }

    /// Disable the handler.
    pub fn disable(&self) {
        self.protocol().disable();
        if let Err(err) = self.communication_state.disable() {
            log::debug!("{err}");
        }
        log::info!("Connection disabled");
    }

    fn mdln_value(&self) -> Value {
        if self.is_host {
            vlist![]
        } else {
            vlist![self.mdln(), self.softrev()]
        }
    }

    fn s1f14_response(&self) -> Result<StreamFunction> {
        let commack = self.on_commack_requested();
        self.stream_function_with(
            1,
            14,
            vdict! {"COMMACK" => commack, "MDLN" => self.mdln_value()},
        )
    }

    fn on_message_received(&self, message: &Message) {
        match self.communication_state.current() {
            CommunicationState::WaitCra => {
                let (stream, function) = (message.header.stream(), message.header.function());
                if stream == 1 && function == 13 {
                    match self.s1f14_response() {
                        Ok(response) => {
                            self.send_response(&response, message.header.system());
                        }
                        Err(err) => log::error!("failed to create S1F14: {err}"),
                    }
                    if let Err(err) = self.communication_state.s1f13received() {
                        log::warn!("{err}");
                    }
                } else if stream == 1 && function == 14 {
                    if let Err(err) = self.communication_state.s1f14received() {
                        log::warn!("{err}");
                    }
                }
            }
            CommunicationState::Communicating => self.secs.handle_stream_function(message),
            _ => {}
        }
    }

    fn on_state_wait_cra(&self) {
        let function = if self.is_host {
            self.stream_function(1, 13)
        } else {
            self.stream_function_with(1, 13, self.mdln_value())
        };

        match function {
            Ok(function) => {
                self.send_stream_function(&function);
            }
            Err(err) => log::error!("failed to create S1F13: {err}"),
        }
    }

    fn on_state_communicating(&self) {
        self.events()
            .fire("handler_communicating", EventData::new());
        let _guard = self.communicating.0.lock().expect("communicating lock");
        self.communicating.1.notify_all();
    }

    fn on_connection_closed(&self) {
        log::info!("Connection was closed");
        self.link_up.store(false, Ordering::SeqCst);
        self.connection_number.fetch_add(1, Ordering::SeqCst);
        if self.communication_state.current() == CommunicationState::Communicating {
            if let Err(err) = self.communication_state.communicationfail() {
                log::warn!("{err}");
            }
        }
    }

    /// Number identifying the current connection, changes when the connection is closed.
    ///
    /// Used to tell a missing reply on the current connection (communication failure) from one
    /// that was cancelled because the connection was closed meanwhile.
    pub(crate) fn connection_number(&self) -> u64 {
        self.connection_number.load(Ordering::SeqCst)
    }

    /// Handle a GEM communication failure that was detected while the link is still up (for
    /// example no reply to a primary message within T3).
    ///
    /// The communication state changes to NOT COMMUNICATING and communication is established
    /// again with S1F13.
    pub fn communication_failure(&self) {
        if self.communication_state.current() != CommunicationState::Communicating {
            return;
        }
        log::warn!("communication failure");
        if let Err(err) = self.communication_state.communicationfail() {
            log::warn!("{err}");
            return;
        }
        if self.link_up.load(Ordering::SeqCst) {
            if let Err(err) = self.communication_state.select() {
                log::warn!("{err}");
            }
        }
    }

    /// COMMACK to reply for a received S1F13.
    pub fn on_commack_requested(&self) -> u8 {
        let callback = self.commack.lock().expect("commack lock").clone();
        callback()
    }

    fn on_s01f01(&self) -> Result<StreamFunction> {
        if self.is_host {
            self.stream_function(1, 2)
        } else {
            self.stream_function_with(1, 2, self.mdln_value())
        }
    }

    /// Send a process program (S7F3). Returns the ACKC7.
    pub fn send_process_program(
        &self,
        ppid: impl Into<Value>,
        ppbody: impl Into<Value>,
    ) -> Result<Value> {
        let ppid = ppid.into();
        log::info!("Send process program {ppid}");
        let function = self.stream_function_with(
            7,
            3,
            vdict! {"PPID" => ppid, "PPBODY" => ppbody_value(ppbody.into())},
        )?;
        Ok(self.request(&function)?.get())
    }

    /// Request a process program (S7F5). Returns PPID and PPBODY.
    ///
    /// Fails with [`Error::Value`](crate::Error::Value) if the remote denied the request (empty
    /// list).
    pub fn request_process_program(&self, ppid: impl Into<Value>) -> Result<(Value, Value)> {
        let ppid = ppid.into();
        log::info!("Request process program {ppid}");
        let message = self
            .send_and_waitfor_response(&self.stream_function_with(7, 5, ppid.clone())?)
            .ok_or_else(|| crate::Error::Connection("no response".to_string()))?;
        if message.data == [0x01, 0x00] {
            return Err(crate::Error::value(format!(
                "process program {ppid} not available"
            )));
        }
        let response = self.decode(Some(&message))?;
        let field = |name: &str| response.field(name).map(|v| v.get()).unwrap_or(Value::None);
        Ok((field("PPID"), field("PPBODY")))
    }

    /// Wait until the communication state is COMMUNICATING. Returns false on timeout.
    pub fn waitfor_communicating(&self, timeout: Option<Duration>) -> bool {
        let deadline = timeout.map(|t| Instant::now() + t);
        let mut guard = self.communicating.0.lock().expect("communicating lock");
        loop {
            if self.communication_state.current() == CommunicationState::Communicating {
                return true;
            }
            match deadline {
                Some(deadline) => {
                    let now = Instant::now();
                    if now >= deadline {
                        return false;
                    }
                    guard = self
                        .communicating
                        .1
                        .wait_timeout(guard, (deadline - now).min(Duration::from_millis(100)))
                        .expect("communicating lock")
                        .0;
                }
                None => {
                    guard = self
                        .communicating
                        .1
                        .wait_timeout(guard, Duration::from_millis(100))
                        .expect("communicating lock")
                        .0;
                }
            }
        }
    }
}
