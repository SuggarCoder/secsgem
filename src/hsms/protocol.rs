//! HSMS protocol implementation.

use std::any::Any;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use super::{
    ConnectionState, ConnectionStateMachine, HsmsBlock, HsmsHeader, HsmsSType, HsmsSettings,
};
use crate::common::protocol::wait_for_data;
use crate::common::{
    Connection, EventData, Header, Message, Protocol, ProtocolCore, ProtocolDispatcher, Settings,
    Timer, COMMUNICATION_LOG,
};
use crate::secs::StreamFunction;

/// Block size for outbound data.
pub const SEND_PACKET_SIZE: usize = 1024 * 1024;

/// HSMS protocol.
///
/// Handles the HSMS connection (select, deselect, linktest, separate) and the transmission of
/// stream/function messages.
///
/// ```no_run
/// use std::sync::Arc;
/// use secsgem::common::Protocol;
/// use secsgem::hsms::{HsmsConnectMode, HsmsSettings};
///
/// let settings = Arc::new(HsmsSettings::new().with_address("10.211.55.33").with_port(5000));
/// let protocol = settings.create_hsms_protocol();
/// protocol.events().register("connected", |_| println!("Connected"));
/// protocol.enable();
/// std::thread::sleep(std::time::Duration::from_secs(3));
/// protocol.disable();
/// ```
pub struct HsmsProtocol {
    core: ProtocolCore,
    settings: Arc<HsmsSettings>,
    weak: Weak<HsmsProtocol>,
    connected: AtomicBool,
    linktest_timeout: Mutex<f64>,
    linktest_timer: Mutex<Option<Timer>>,
    connection_state: ConnectionStateMachine,
    dispatcher: ProtocolDispatcher<HsmsBlock>,
}

impl fmt::Debug for HsmsProtocol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

impl fmt::Display for HsmsProtocol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "HsmsProtocol {{")?;
        for (index, (key, value)) in self.serialize_data().iter().enumerate() {
            if index > 0 {
                write!(f, ", ")?;
            }
            write!(f, "'{key}': {value}")?;
        }
        write!(f, "}}")
    }
}

impl HsmsProtocol {
    /// Create the protocol.
    pub fn new(settings: Arc<HsmsSettings>) -> Arc<Self> {
        let protocol = Arc::new_cyclic(|weak: &Weak<HsmsProtocol>| Self {
            core: ProtocolCore::new(settings.clone()),
            settings,
            weak: weak.clone(),
            connected: AtomicBool::new(false),
            linktest_timeout: Mutex::new(30.0),
            linktest_timer: Mutex::new(None),
            connection_state: ConnectionStateMachine::new(),
            dispatcher: ProtocolDispatcher::new(),
        });

        let weak = protocol.weak.clone();
        protocol
            .connection_state
            .on_enter(ConnectionState::Connected, move |_| {
                if let Some(protocol) = weak.upgrade() {
                    protocol.on_state_connect();
                }
            });
        let weak = protocol.weak.clone();
        protocol
            .connection_state
            .on_leave(ConnectionState::Connected, move |_| {
                if let Some(protocol) = weak.upgrade() {
                    protocol.on_state_disconnect();
                }
            });
        let weak = protocol.weak.clone();
        protocol
            .connection_state
            .on_enter(ConnectionState::ConnectedSelected, move |_| {
                if let Some(protocol) = weak.upgrade() {
                    protocol
                        .core
                        .events()
                        .fire("communicating", EventData::new());
                }
            });

        protocol
    }

    /// HSMS settings.
    pub fn hsms_settings(&self) -> &Arc<HsmsSettings> {
        &self.settings
    }

    /// The connection state machine.
    pub fn connection_state(&self) -> &ConnectionStateMachine {
        &self.connection_state
    }

    /// Check if the TCP connection is established.
    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }

    /// Set the interval of linktest requests in seconds (default: 30), effective with the next connection.
    pub fn set_linktest_timeout(&self, value: f64) {
        *self.linktest_timeout.lock().expect("linktest lock") = value;
    }

    /// Get the connection, creating it if required.
    pub fn connection(&self) -> &Arc<dyn Connection> {
        self.core.connection_or_init(|| {
            let connection = self.settings.create_connection();
            let events = connection.events();

            let weak = self.weak.clone();
            events.connected.register(move |_| {
                if let Some(protocol) = weak.upgrade() {
                    protocol.on_connected();
                }
            });
            let weak = self.weak.clone();
            events.data.register(move |data| {
                if let Some(protocol) = weak.upgrade() {
                    protocol.core.receive_buffer().append(data);
                    protocol.dispatcher.trigger_receiver();
                }
            });
            let weak = self.weak.clone();
            events.disconnecting.register(move |_| {
                if let Some(protocol) = weak.upgrade() {
                    protocol.send_separate_req();
                }
            });
            let weak = self.weak.clone();
            events.disconnected.register(move |_| {
                if let Some(protocol) = weak.upgrade() {
                    protocol.on_disconnected();
                }
            });

            connection
        })
    }

    fn start_linktest_timer(&self) {
        let weak = self.weak.clone();
        let timeout = *self.linktest_timeout.lock().expect("linktest lock");
        let timer = Timer::start_secs(timeout, "secsgem_hsmsProtocol_linktestTimer", move || {
            if let Some(protocol) = weak.upgrade() {
                protocol.send_linktest_req();
                if protocol
                    .connection_state
                    .is_active(ConnectionState::Connected)
                {
                    protocol.start_linktest_timer();
                }
            }
        });
        if let Some(old) = self
            .linktest_timer
            .lock()
            .expect("linktest lock")
            .replace(timer)
        {
            old.cancel();
        }
    }

    fn on_state_connect(&self) {
        self.start_linktest_timer();

        if self.settings.is_active() {
            let weak = self.weak.clone();
            let spawned = std::thread::Builder::new()
                .name("secsgem_hsmsProtocol_sendSelectReqThread".to_string())
                .spawn(move || {
                    if let Some(protocol) = weak.upgrade() {
                        if protocol.send_select_req().is_none() {
                            log::warn!("select request failed");
                        }
                    }
                });
            if let Err(err) = spawned {
                log::error!("failed to start select thread: {err}");
            }
        }
    }

    fn on_state_disconnect(&self) {
        if let Some(timer) = self.linktest_timer.lock().expect("linktest lock").take() {
            timer.cancel();
        }
    }

    fn on_connected(&self) {
        self.connected.store(true, Ordering::SeqCst);

        let receiver = self.weak.clone();
        let dispatcher = self.weak.clone();
        self.dispatcher.start(
            self.settings.as_ref(),
            move || {
                if let Some(protocol) = receiver.upgrade() {
                    protocol.process_send_queue();
                    protocol.process_received_data();
                }
            },
            move |block| {
                if let Some(protocol) = dispatcher.upgrade() {
                    protocol
                        .on_message_received(Message::new(Header::Hsms(block.header), block.data));
                }
            },
        );

        if let Err(err) = self.connection_state.connect() {
            log::warn!("{err}");
        }

        self.core.events().fire("connected", EventData::new());
    }

    fn on_disconnected(&self) {
        self.connected.store(false, Ordering::SeqCst);
        if let Err(err) = self.connection_state.disconnect() {
            log::debug!("{err}");
        }

        self.dispatcher.stop();
        self.core.fail_pending_sends();
        self.core.receive_buffer().clear();

        // handlers see the disconnect before threads waiting for a reply wake up, so they don't
        // take the missing reply for a timeout on a working connection
        self.core.events().fire("disconnected", EventData::new());
        self.core.cancel_responses();
    }

    fn process_send_queue(&self) {
        while let Some(info) = self.core.next_send_block() {
            let mut result = true;
            for packet in info.data().chunks(SEND_PACKET_SIZE) {
                if !self.connection().send_data(packet) {
                    result = false;
                    break;
                }
            }
            info.resolve(result);
        }
    }

    fn process_received_data(&self) {
        let buffer = self.core.receive_buffer();

        while buffer.len() > 3 {
            let Some(length_data) = wait_for_data(buffer, &self.dispatcher, 4, true) else {
                return;
            };
            let length = u32::from_be_bytes([
                length_data[0],
                length_data[1],
                length_data[2],
                length_data[3],
            ]) as usize
                + 4;

            let Some(data) = wait_for_data(buffer, &self.dispatcher, length, false) else {
                return;
            };

            match HsmsBlock::decode(&data) {
                Ok(block) => self.dispatcher.queue_block(block),
                Err(err) => log::warn!("failed to decode HSMS block: {err}"),
            }
        }
    }

    fn reject_if_disconnecting(&self, header: &HsmsHeader) -> bool {
        if self.connection().disconnecting() {
            self.send_reject_rsp(header.system, header.s_type, 4);
            return true;
        }
        false
    }

    fn handle_hsms_request(&self, message: Message) {
        let Some(header) = message.header.as_hsms().copied() else {
            return;
        };

        log::info!(target: COMMUNICATION_LOG, "< {message}\n  {}", header.s_type.text());

        match header.s_type {
            HsmsSType::SelectReq => {
                if !self.reject_if_disconnecting(&header) {
                    self.send_select_rsp(header.system);
                    if let Err(err) = self.connection_state.select() {
                        log::warn!("{err}");
                    }
                }
            }
            HsmsSType::SelectRsp => {
                if let Err(err) = self.connection_state.select() {
                    log::warn!("{err}");
                }
                self.core.deliver_response(&message);
            }
            HsmsSType::DeselectReq => {
                if !self.reject_if_disconnecting(&header) {
                    self.send_deselect_rsp(header.system);
                    if let Err(err) = self.connection_state.deselect() {
                        log::warn!("{err}");
                    }
                }
            }
            HsmsSType::DeselectRsp => {
                if let Err(err) = self.connection_state.deselect() {
                    log::warn!("{err}");
                }
                self.core.deliver_response(&message);
            }
            HsmsSType::LinktestReq => {
                if !self.reject_if_disconnecting(&header) {
                    self.send_linktest_rsp(header.system);
                }
            }
            _ => {
                self.core.deliver_response(&message);
            }
        }
    }

    fn on_message_received(&self, message: Message) {
        let Some(header) = message.header.as_hsms().copied() else {
            return;
        };

        if header.s_type != HsmsSType::DataMessage {
            self.handle_hsms_request(message);
            return;
        }

        match self
            .settings
            .streams_functions()
            .decode_message(Some(&message))
        {
            Ok(function) => log::info!(target: COMMUNICATION_LOG, "< {message}\n{function}"),
            Err(err) => log::info!(target: COMMUNICATION_LOG, "< {message}\n(undecodable: {err})"),
        }

        if self.connection_state.current() != ConnectionState::ConnectedSelected {
            log::warn!("received message when not selected");

            let reject = HsmsHeader::reject_req(header.system, header.s_type, 4);
            self.send_control(reject);
            return;
        }

        if !self.core.deliver_response(&message) {
            self.core.fire_message_received(message);
        }
    }

    fn send_control(&self, header: HsmsHeader) -> bool {
        let message = Message::new(Header::Hsms(header), Vec::new());
        log::info!(target: COMMUNICATION_LOG, "> {message}\n  {}", header.s_type.text());
        self.send_message(&message)
    }

    fn send_control_and_wait(&self, create: impl FnOnce(u32) -> HsmsHeader) -> Option<Message> {
        let system = self.get_next_system_counter();
        let receiver = self.core.create_response_queue(system);

        if !self.send_control(create(system)) {
            self.core.remove_response_queue(system);
            return None;
        }

        self.core
            .wait_response(system, &receiver, self.settings.timeouts().t6)
    }

    /// Send a select request and wait for the response.
    pub fn send_select_req(&self) -> Option<Message> {
        self.send_control_and_wait(HsmsHeader::select_req)
    }

    /// Send a select response.
    pub fn send_select_rsp(&self, system: u32) -> bool {
        self.send_control(HsmsHeader::select_rsp(system))
    }

    /// Send a linktest request and wait for the response.
    pub fn send_linktest_req(&self) -> Option<Message> {
        self.send_control_and_wait(HsmsHeader::linktest_req)
    }

    /// Send a linktest response.
    pub fn send_linktest_rsp(&self, system: u32) -> bool {
        self.send_control(HsmsHeader::linktest_rsp(system))
    }

    /// Send a deselect request and wait for the response.
    pub fn send_deselect_req(&self) -> Option<Message> {
        self.send_control_and_wait(HsmsHeader::deselect_req)
    }

    /// Send a deselect response.
    pub fn send_deselect_rsp(&self, system: u32) -> bool {
        self.send_control(HsmsHeader::deselect_rsp(system))
    }

    /// Send a reject response.
    pub fn send_reject_rsp(&self, system: u32, s_type: HsmsSType, reason: u8) -> bool {
        self.send_control(HsmsHeader::reject_req(system, s_type, reason))
    }

    /// Send a separate request. Returns the system id, or `None` if sending failed.
    pub fn send_separate_req(&self) -> Option<u32> {
        let system = self.get_next_system_counter();
        if self.send_control(HsmsHeader::separate_req(system)) {
            Some(system)
        } else {
            None
        }
    }
}

impl Protocol for HsmsProtocol {
    fn core(&self) -> &ProtocolCore {
        &self.core
    }

    fn enable(&self) {
        self.connection().enable();
    }

    fn disable(&self) {
        self.connection().disable();
    }

    fn create_message_for_function(
        &self,
        function: &StreamFunction,
        system: u32,
    ) -> crate::Result<Message> {
        let header = HsmsHeader::stream_function(
            system,
            function.stream(),
            function.function(),
            function.def().is_reply_required,
            self.settings.device_id(),
        );
        Ok(Message::new(Header::Hsms(header), function.encode()?))
    }

    fn send_message(&self, message: &Message) -> bool {
        let header = match message.header {
            Header::Hsms(header) => header,
            ref other => HsmsHeader::stream_function(
                other.system(),
                other.stream(),
                other.function(),
                other.require_response(),
                other.device_id(),
            ),
        };

        if !self.dispatcher.is_running() {
            return false;
        }

        let info = self
            .core
            .queue_send_block(HsmsBlock::new(header, message.data.clone()).encode());
        self.dispatcher.trigger_receiver();
        info.wait()
    }

    fn serialize_data(&self) -> Vec<(&'static str, String)> {
        vec![
            ("address", self.settings.address().to_string()),
            ("port", self.settings.port().to_string()),
            ("connect_mode", self.settings.connect_mode().to_string()),
            ("device_id", self.settings.device_id().to_string()),
            ("name", self.settings.name()),
            (
                "connected",
                if self.is_connected() { "True" } else { "False" }.to_string(),
            ),
        ]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
