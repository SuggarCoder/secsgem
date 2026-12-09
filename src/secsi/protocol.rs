//! SECS-I protocol implementation (used for serial and TCP transports).

use std::any::Any;
use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use super::{SecsIBlock, SecsIHeader, SecsIMessage};
use crate::common::{
    Connection, DeviceType, EventData, Header, Message, Protocol, ProtocolCore, ProtocolDispatcher,
    Settings, COMMUNICATION_LOG,
};
use crate::secs::StreamFunction;

/// Enquire, request to send a block
pub const ENQ: u8 = 0b0000_0101;
/// End of transmission, ready to receive a block
pub const EOT: u8 = 0b0000_0100;
/// Block received correctly
pub const ACK: u8 = 0b0000_0110;
/// Block not received correctly
pub const NAK: u8 = 0b0001_0101;

/// SECS-I protocol.
pub struct SecsIProtocol {
    core: ProtocolCore,
    weak: Weak<SecsIProtocol>,
    dispatcher: ProtocolDispatcher<SecsIBlock>,
    incomplete_messages: Mutex<HashMap<u32, SecsIMessage>>,
}

impl fmt::Debug for SecsIProtocol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SecsIProtocol {:?}", self.serialize_data())
    }
}

impl SecsIProtocol {
    /// Create the protocol.
    pub fn new(settings: Arc<dyn Settings>) -> Arc<Self> {
        Arc::new_cyclic(|weak| Self {
            core: ProtocolCore::new(settings),
            weak: weak.clone(),
            dispatcher: ProtocolDispatcher::new(),
            incomplete_messages: Mutex::new(HashMap::new()),
        })
    }

    /// Get the connection, creating it if required.
    pub fn connection(&self) -> &Arc<dyn Connection> {
        self.core.connection_or_init(|| {
            let connection = self.core.settings().create_connection();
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
            events.disconnected.register(move |_| {
                if let Some(protocol) = weak.upgrade() {
                    protocol.on_disconnected();
                }
            });

            connection
        })
    }

    fn on_connected(&self) {
        let receiver = self.weak.clone();
        let dispatcher = self.weak.clone();
        self.dispatcher.start(
            self.core.settings().as_ref(),
            move || {
                if let Some(protocol) = receiver.upgrade() {
                    protocol.process_send_queue();
                    protocol.process_received_data();
                }
            },
            move |block| {
                if let Some(protocol) = dispatcher.upgrade() {
                    protocol.dispatch_block(block);
                }
            },
        );

        self.core.events().fire("connected", EventData::new());
        self.core.events().fire("communicating", EventData::new());
    }

    fn on_disconnected(&self) {
        self.core.fail_pending_responses();
        self.core.events().fire("disconnected", EventData::new());
        self.dispatcher.stop();
        self.core.fail_pending_sends();
        self.core.receive_buffer().clear();
        self.incomplete_messages
            .lock()
            .expect("message lock")
            .clear();
    }

    /// Wait for a byte from the remote, up to T2.
    fn wait_for_byte(&self, peek: bool) -> Option<u8> {
        let deadline =
            Instant::now() + Duration::from_secs_f64(self.core.settings().timeouts().t2.max(0.0));
        loop {
            if let Some(byte) = self
                .core
                .receive_buffer()
                .wait_for_byte(peek, Some(Duration::from_millis(200)))
            {
                return Some(byte);
            }
            if self.dispatcher.is_stopping() || Instant::now() >= deadline {
                return None;
            }
        }
    }

    /// Wait for data from the remote, up to T2.
    fn wait_for(&self, size: usize) -> Option<Vec<u8>> {
        let deadline =
            Instant::now() + Duration::from_secs_f64(self.core.settings().timeouts().t2.max(0.0));
        loop {
            if let Some(data) =
                self.core
                    .receive_buffer()
                    .wait_for(size, false, Some(Duration::from_millis(200)))
            {
                return Some(data);
            }
            if self.dispatcher.is_stopping() || Instant::now() >= deadline {
                return None;
            }
        }
    }

    fn send_byte(&self, byte: u8) -> bool {
        self.connection().send_data(&[byte])
    }

    fn process_send_queue(&self) {
        while self.core.has_send_blocks() {
            self.send_byte(ENQ);

            let Some(response) = self.wait_for_byte(true) else {
                if let Some(info) = self.core.next_send_block() {
                    info.resolve(false);
                }
                continue;
            };

            if response == ENQ && self.core.settings().device_type() == DeviceType::Host {
                // line contention: the host yields to the equipment
                self.process_received_data();
                continue;
            }

            self.core.receive_buffer().pop_byte();

            let Some(info) = self.core.next_send_block() else {
                return;
            };

            if !self.connection().send_data(info.data()) {
                info.resolve(false);
                continue;
            }

            let data_response = self.wait_for_byte(false);
            info.resolve(data_response == Some(ACK));
        }
    }

    fn process_received_data(&self) {
        while !self.core.receive_buffer().is_empty() {
            let Some(byte) = self.core.receive_buffer().pop_byte() else {
                return;
            };

            if byte != ENQ {
                log::info!("Expected ENQ, received '{byte}'. Ignoring");
                continue;
            }

            self.send_byte(EOT);

            let Some(length) = self.wait_for_byte(true) else {
                return;
            };

            let Some(data) = self.wait_for(usize::from(length) + 3) else {
                return;
            };

            match SecsIBlock::decode(&data) {
                Ok(Some(block)) => {
                    self.dispatcher.queue_block(block);
                    self.send_byte(ACK);
                }
                Ok(None) | Err(_) => {
                    self.send_byte(NAK);
                    return;
                }
            }
        }
    }

    fn dispatch_block(&self, block: SecsIBlock) {
        let system = block.header.system;
        let complete = {
            let mut incomplete = self.incomplete_messages.lock().expect("message lock");
            match incomplete.get_mut(&system) {
                Some(message) => message.add_block(block),
                None => {
                    incomplete.insert(system, SecsIMessage::from_block(block));
                }
            }

            if incomplete.get(&system).is_some_and(SecsIMessage::complete) {
                incomplete.remove(&system)
            } else {
                None
            }
        };

        if let Some(message) = complete {
            self.on_message_received(message.into());
        }
    }

    fn on_message_received(&self, message: Message) {
        match self
            .core
            .settings()
            .streams_functions()
            .decode_message(Some(&message))
        {
            Ok(function) => log::info!(target: COMMUNICATION_LOG, "< {message}\n{function}"),
            Err(err) => log::info!(target: COMMUNICATION_LOG, "< {message}\n(undecodable: {err})"),
        }

        if !self.core.deliver_response(&message) {
            self.core.fire_message_received(message);
        }
    }
}

impl Protocol for SecsIProtocol {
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
        let settings = self.core.settings();
        let header = SecsIHeader::new(system, settings.device_id())
            .with_stream_function(function.stream(), function.function())
            .with_require_response(function.def().is_reply_required)
            .with_from_equipment(settings.device_type() == DeviceType::Equipment);
        Ok(Message::new(Header::SecsI(header), function.encode()?))
    }

    fn send_message(&self, message: &Message) -> bool {
        let header = match message.header {
            Header::SecsI(header) => header,
            ref other => SecsIHeader::new(other.system(), other.device_id())
                .with_stream_function(other.stream(), other.function())
                .with_require_response(other.require_response())
                .with_from_equipment(self.core.settings().device_type() == DeviceType::Equipment),
        };

        if !self.dispatcher.is_running() {
            return false;
        }

        for block in SecsIMessage::new(header, &message.data).blocks() {
            let info = self.core.queue_send_block(block.encode());
            self.dispatcher.trigger_receiver();
            if !info.wait() {
                return false;
            }
        }

        true
    }

    fn serialize_data(&self) -> Vec<(&'static str, String)> {
        self.core.settings().serialize_data()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
