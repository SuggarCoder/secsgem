//! Handler for SECS messages, dispatching received stream/functions to callbacks.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, Weak};

use crate::common::helpers::call_guarded;
use crate::common::worker::Worker;
use crate::common::{EventProducer, Message, Protocol, Settings};
use crate::secs::data_items::DataItems;
use crate::secs::{StreamFunction, Value};
use crate::{vdict, Error, Result};

/// Callback for a received stream/function.
///
/// The returned function (if any) is sent as response. If the callback returns an error, an
/// abort message (function 0) is sent.
pub type StreamFunctionCallback =
    Arc<dyn Fn(&SecsHandler, &Message) -> Result<Option<StreamFunction>> + Send + Sync>;

/// Handler for SECS stream/functions.
///
/// Received messages are passed to the callback registered for their stream and function. User
/// callbacks (registered with [`SecsHandler::register_stream_function`]) take precedence over the
/// built-in handlers of the GEM layer. Unknown functions are answered with S9F5.
pub struct SecsHandler {
    settings: Arc<dyn Settings>,
    protocol: Arc<dyn Protocol>,
    weak: Weak<SecsHandler>,
    callbacks: Mutex<HashMap<(u8, u8), StreamFunctionCallback>>,
    default_callbacks: Mutex<HashMap<(u8, u8), StreamFunctionCallback>>,
}

impl fmt::Debug for SecsHandler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SecsHandler {:?}", self.protocol.serialize_data())
    }
}

impl SecsHandler {
    /// Create a handler, creating the protocol from the settings.
    pub fn new(settings: Arc<dyn Settings>) -> Arc<Self> {
        let handler = Self::detached(settings.clone());
        let weak = handler.weak.clone();
        // handle messages on a separate thread, so slow callbacks don't block the protocol
        // dispatcher (which also delivers responses and handles linktest/control messages)
        let worker = Worker::new(
            settings.generate_thread_name("message_handler"),
            move |message: Message| {
                if let Some(handler) = weak.upgrade() {
                    handler.handle_stream_function(&message);
                }
            },
        );
        handler.events().register("message_received", move |data| {
            if let Some(message) = data.message() {
                worker.push(message.clone());
            }
        });
        handler
    }

    /// Create a handler that doesn't process received messages on its own.
    pub(crate) fn detached(settings: Arc<dyn Settings>) -> Arc<Self> {
        let protocol = settings.clone().create_protocol();
        Arc::new_cyclic(|weak| Self {
            settings,
            protocol,
            weak: weak.clone(),
            callbacks: Mutex::new(HashMap::new()),
            default_callbacks: Mutex::new(HashMap::new()),
        })
    }

    /// Settings of the handler.
    pub fn settings(&self) -> &Arc<dyn Settings> {
        &self.settings
    }

    /// Protocol used by the handler.
    pub fn protocol(&self) -> &Arc<dyn Protocol> {
        &self.protocol
    }

    /// Container with data items.
    pub fn data_items(&self) -> &DataItems {
        self.settings.data_items()
    }

    /// Protocol events.
    pub fn events(&self) -> &EventProducer {
        self.protocol.events()
    }

    /// Enable the connection.
    pub fn enable(&self) {
        self.protocol.enable();
    }

    /// Disable the connection.
    pub fn disable(&self) {
        self.protocol.disable();
    }

    /// Send a response for a system id.
    pub fn send_response(&self, function: &StreamFunction, system: u32) -> bool {
        self.protocol.send_response(function, system)
    }

    /// Send a function and wait for the response.
    pub fn send_and_waitfor_response(&self, function: &StreamFunction) -> Option<Message> {
        self.protocol.send_and_waitfor_response(function)
    }

    /// Send a function without waiting for a response.
    pub fn send_stream_function(&self, function: &StreamFunction) -> bool {
        self.protocol.send_stream_function(function)
    }

    /// Register a callback for a stream and function, replacing any built-in handler.
    pub fn register_stream_function(
        &self,
        stream: u8,
        function: u8,
        callback: impl Fn(&SecsHandler, &Message) -> Result<Option<StreamFunction>>
            + Send
            + Sync
            + 'static,
    ) {
        self.callbacks
            .lock()
            .expect("callback lock")
            .insert((stream, function), Arc::new(callback));
    }

    /// Unregister the user callback for a stream and function.
    pub fn unregister_stream_function(&self, stream: u8, function: u8) {
        self.callbacks
            .lock()
            .expect("callback lock")
            .remove(&(stream, function));
    }

    /// Register a built-in handler, used if no user callback is registered.
    pub(crate) fn register_default(
        &self,
        stream: u8,
        function: u8,
        callback: impl Fn(&SecsHandler, &Message) -> Result<Option<StreamFunction>>
            + Send
            + Sync
            + 'static,
    ) {
        self.default_callbacks
            .lock()
            .expect("callback lock")
            .insert((stream, function), Arc::new(callback));
    }

    /// Check if a callback (user or built-in) is available for a stream and function.
    pub fn has_callback(&self, stream: u8, function: u8) -> bool {
        self.callback(stream, function).is_some()
    }

    fn callback(&self, stream: u8, function: u8) -> Option<StreamFunctionCallback> {
        let user = self
            .callbacks
            .lock()
            .expect("callback lock")
            .get(&(stream, function))
            .cloned();
        user.or_else(|| {
            self.default_callbacks
                .lock()
                .expect("callback lock")
                .get(&(stream, function))
                .cloned()
        })
    }

    fn handle_unknown_function(&self, message: &Message) {
        log::warn!(
            "unexpected function received S{:02}F{:02}\n{}",
            message.header.stream(),
            message.header.function(),
            message.header
        );

        if message.header.require_response() {
            match self.stream_function_with(9, 5, Value::bytes(message.header.encode())) {
                Ok(function) => {
                    self.send_response(&function, message.header.system());
                }
                Err(err) => log::error!("failed to create S9F5: {err}"),
            }
        }
    }

    /// Pass a received message to its callback and send the response.
    pub fn handle_stream_function(&self, message: &Message) {
        let stream = message.header.stream();
        let function = message.header.function();

        let Some(callback) = self.callback(stream, function) else {
            self.handle_unknown_function(message);
            return;
        };

        let result = call_guarded("stream function", || callback(self, message))
            .unwrap_or_else(|| Err(Error::value("callback panicked")));

        match result {
            Ok(Some(response)) => {
                self.send_response(&response, message.header.system());
            }
            Ok(None) => {}
            Err(err) => {
                log::error!("Callback aborted because of error, abort sent: {err}");
                match self.stream_function(stream, 0) {
                    Ok(abort) => {
                        self.send_response(&abort, message.header.system());
                    }
                    Err(err) => log::error!("failed to create abort message: {err}"),
                }
            }
        }
    }

    /// Create an empty function object for a stream and function.
    pub fn stream_function(&self, stream: u8, function: u8) -> Result<StreamFunction> {
        let def = self
            .settings
            .streams_functions()
            .function(stream, function)
            .ok_or_else(|| {
                Error::key(format!(
                    "Undefined function requested: S{stream:02}F{function:02}"
                ))
            })?;
        Ok(StreamFunction::new(def))
    }

    /// Create a function object for a stream and function with a value.
    pub fn stream_function_with(
        &self,
        stream: u8,
        function: u8,
        value: impl Into<Value>,
    ) -> Result<StreamFunction> {
        let mut result = self.stream_function(stream, function)?;
        result.set(value)?;
        Ok(result)
    }

    /// Decode a message to a function object.
    pub fn decode(&self, message: Option<&Message>) -> Result<StreamFunction> {
        self.settings.streams_functions().decode_message(message)
    }

    /// Send a function, wait for the response and decode it.
    pub fn request(&self, function: &StreamFunction) -> Result<StreamFunction> {
        let response = self.send_and_waitfor_response(function);
        if response.is_none() {
            return Err(Error::Connection(format!(
                "no response for S{:02}F{:02}",
                function.stream(),
                function.function()
            )));
        }
        self.decode(response.as_ref())
    }

    /// Disable all collection events.
    pub fn disable_ceids(&self) -> Result<Option<Message>> {
        log::info!("Disable all collection events");
        let function = self.stream_function_with(
            2,
            37,
            vdict! {"CEED" => false, "CEID" => Vec::<Value>::new()},
        )?;
        Ok(self.send_and_waitfor_response(&function))
    }

    /// Disable all collection event reports.
    pub fn disable_ceid_reports(&self) -> Result<Option<Message>> {
        log::info!("Disable all collection event reports");
        let function = self.stream_function_with(
            2,
            33,
            vdict! {"DATAID" => 0, "DATA" => Vec::<Value>::new()},
        )?;
        Ok(self.send_and_waitfor_response(&function))
    }

    /// Get the list of available status variables (all if `svs` is empty).
    pub fn list_svs(&self, svs: impl Into<Value>) -> Result<StreamFunction> {
        log::info!("Get list of status variables");
        self.request(&self.stream_function_with(1, 11, svs)?)
    }

    /// Request the values of status variables.
    pub fn request_svs(&self, svs: impl Into<Value>) -> Result<StreamFunction> {
        let svs = svs.into();
        log::info!("Get value of status variables {svs}");
        self.request(&self.stream_function_with(1, 3, svs)?)
    }

    /// Request the value of one status variable.
    pub fn request_sv(&self, sv_id: impl Into<Value>) -> Result<Value> {
        let sv_id = sv_id.into();
        log::info!("Get value of status variable {sv_id}");
        let result = self.request_svs(vec![sv_id])?;
        result
            .at(0)
            .map(|v| v.get())
            .ok_or_else(|| Error::index("status variable response is empty"))
    }

    /// Get the list of available equipment constants (all if `ecs` is empty).
    pub fn list_ecs(&self, ecs: impl Into<Value>) -> Result<StreamFunction> {
        log::info!("Get list of equipment constants");
        self.request(&self.stream_function_with(2, 29, ecs)?)
    }

    /// Request the values of equipment constants.
    pub fn request_ecs(&self, ecs: impl Into<Value>) -> Result<StreamFunction> {
        let ecs = ecs.into();
        log::info!("Get value of equipment constants {ecs}");
        self.request(&self.stream_function_with(2, 13, ecs)?)
    }

    /// Request the value of one equipment constant.
    pub fn request_ec(&self, ec_id: impl Into<Value>) -> Result<StreamFunction> {
        let ec_id = ec_id.into();
        log::info!("Get value of equipment constant {ec_id}");
        self.request_ecs(vec![ec_id])
    }

    /// Set the values of equipment constants (list of `[id, value]` pairs). Returns the EAC.
    pub fn set_ecs(&self, ecs: impl Into<Value>) -> Result<Value> {
        let ecs = ecs.into();
        log::info!("Set value of equipment constants {ecs}");
        Ok(self.request(&self.stream_function_with(2, 15, ecs)?)?.get())
    }

    /// Set the value of one equipment constant. Returns the EAC.
    pub fn set_ec(&self, ec_id: impl Into<Value>, value: impl Into<Value>) -> Result<Value> {
        let ec_id = ec_id.into();
        let value = value.into();
        log::info!("Set value of equipment constant {ec_id} to {value}");
        self.set_ecs(vec![Value::List(vec![ec_id, value])])
    }

    /// Send a text to an equipment terminal.
    pub fn send_equipment_terminal(&self, terminal_id: u8, text: &str) -> Result<Option<Message>> {
        log::info!("Send text to terminal {terminal_id}");
        let function =
            self.stream_function_with(10, 3, vdict! {"TID" => terminal_id, "TEXT" => text})?;
        Ok(self.send_and_waitfor_response(&function))
    }

    /// Check if the remote is still replying (S1F1).
    pub fn are_you_there(&self) -> Result<Option<Message>> {
        log::info!("Requesting 'are you there'");
        Ok(self.send_and_waitfor_response(&self.stream_function(1, 1)?))
    }
}
