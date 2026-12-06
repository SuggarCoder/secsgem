//! Mocks shared by the integration tests.

#![allow(dead_code)]

use std::any::Any;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use secsgem::common::{
    CommonSettings, Connection, ConnectionEvents, EventData, GenericHeader, Header, Message,
    Protocol, ProtocolCore, Settings,
};
use secsgem::hsms::{HsmsBlock, HsmsMessage};
use secsgem::secs::StreamFunction;

/// Default timeout when waiting for messages.
pub const TIMEOUT: Duration = Duration::from_secs(5);

/// Collected messages that can be waited for.
pub struct Inbox<T> {
    items: Mutex<Vec<T>>,
    condition: Condvar,
}

impl<T> Default for Inbox<T> {
    fn default() -> Self {
        Self {
            items: Mutex::new(Vec::new()),
            condition: Condvar::new(),
        }
    }
}

impl<T> Inbox<T> {
    pub fn push(&self, item: T) {
        self.items.lock().unwrap().push(item);
        self.condition.notify_all();
    }

    /// Wait for (and remove) the first item matching the predicate.
    pub fn expect(&self, predicate: impl Fn(&T) -> bool, timeout: Duration) -> Option<T> {
        let deadline = Instant::now() + timeout;
        let mut items = self.items.lock().unwrap();
        loop {
            if let Some(index) = items.iter().position(&predicate) {
                return Some(items.remove(index));
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            items = self
                .condition
                .wait_timeout(items, deadline - now)
                .unwrap()
                .0;
        }
    }

    pub fn len(&self) -> usize {
        self.items.lock().unwrap().len()
    }

    pub fn clear(&self) {
        self.items.lock().unwrap().clear();
    }
}

/// Settings creating a [`MockProtocol`].
pub struct MockSettings {
    common: CommonSettings,
    protocol: OnceLock<Arc<MockProtocol>>,
}

impl std::fmt::Debug for MockSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MockSettings")
    }
}

impl MockSettings {
    pub fn new() -> Arc<Self> {
        Self::with_common(CommonSettings::default())
    }

    pub fn with_common(common: CommonSettings) -> Arc<Self> {
        Arc::new(Self {
            common,
            protocol: OnceLock::new(),
        })
    }

    /// The protocol (created on first use).
    pub fn protocol(self: &Arc<Self>) -> Arc<MockProtocol> {
        self.protocol
            .get_or_init(|| MockProtocol::new(self.clone() as Arc<dyn Settings>))
            .clone()
    }
}

impl Settings for MockSettings {
    fn common(&self) -> &CommonSettings {
        &self.common
    }

    fn name(&self) -> String {
        "Mock".to_string()
    }

    fn generate_thread_name(&self, functionality: &str) -> String {
        format!("secsgem_Mock_{functionality}")
    }

    fn create_connection(&self) -> Arc<dyn Connection> {
        panic!("mock settings have no connection")
    }

    fn create_protocol(self: Arc<Self>) -> Arc<dyn Protocol> {
        self.protocol()
    }
}

/// Protocol recording sent messages and allowing to inject received messages.
pub struct MockProtocol {
    core: ProtocolCore,
    pub sent: Inbox<Message>,
}

impl MockProtocol {
    pub fn new(settings: Arc<dyn Settings>) -> Arc<Self> {
        Arc::new(Self {
            core: ProtocolCore::new(settings),
            sent: Inbox::default(),
        })
    }

    /// Simulate an established connection.
    pub fn simulate_connect(&self) {
        self.events().fire("connected", EventData::new());
        self.events().fire("communicating", EventData::new());
    }

    /// Simulate a disconnect.
    pub fn simulate_disconnect(&self) {
        self.core.cancel_responses();
        self.events().fire("disconnected", EventData::new());
    }

    /// Inject a received message.
    pub fn simulate_message(&self, message: Message) {
        if !self.core.deliver_response(&message) {
            self.core.fire_message_received(message);
        }
    }

    /// Inject a function as received message.
    pub fn simulate_function(&self, function: &StreamFunction, system: u32) {
        let message = self.create_message_for_function(function, system).unwrap();
        self.simulate_message(message);
    }

    /// Wait for a sent message.
    pub fn expect_message(&self, predicate: impl Fn(&Message) -> bool) -> Option<Message> {
        self.sent.expect(predicate, TIMEOUT)
    }

    pub fn expect_system(&self, system: u32) -> Option<Message> {
        self.expect_message(|m| m.header.system() == system)
    }

    pub fn expect_function(&self, function: u8) -> Option<Message> {
        self.expect_message(|m| m.header.function() == function)
    }

    pub fn expect_stream(&self, stream: u8) -> Option<Message> {
        self.expect_message(|m| m.header.stream() == stream)
    }

    pub fn expect_stream_function(&self, stream: u8, function: u8) -> Option<Message> {
        self.expect_message(|m| m.header.stream() == stream && m.header.function() == function)
    }
}

impl Protocol for MockProtocol {
    fn core(&self) -> &ProtocolCore {
        &self.core
    }

    fn enable(&self) {}

    fn disable(&self) {}

    fn create_message_for_function(
        &self,
        function: &StreamFunction,
        system: u32,
    ) -> secsgem::Result<Message> {
        Ok(Message::new(
            Header::Generic(GenericHeader::new(
                system,
                0,
                function.stream(),
                function.function(),
                function.def().is_reply_required,
            )),
            function.encode()?,
        ))
    }

    fn send_message(&self, message: &Message) -> bool {
        self.sent.push(message.clone());
        true
    }

    fn serialize_data(&self) -> Vec<(&'static str, String)> {
        vec![("mock", "True".to_string())]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Connection for HSMS protocol tests, recording sent blocks.
#[derive(Default)]
pub struct MockHsmsConnection {
    events: ConnectionEvents,
    pub blocks: Inbox<HsmsBlock>,
    disconnecting: AtomicBool,
    connected: AtomicBool,
    fail_next_send: AtomicBool,
    buffer: Mutex<Vec<u8>>,
}

impl MockHsmsConnection {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn simulate_connect(&self) {
        self.connected.store(true, Ordering::SeqCst);
        self.events.connected.call(&());
    }

    pub fn simulate_disconnect(&self) {
        self.events.disconnecting.call(&());
        self.connected.store(false, Ordering::SeqCst);
        self.events.disconnected.call(&());
    }

    pub fn simulate_message(&self, message: HsmsMessage) {
        let data = HsmsBlock::new(message.header, message.data).encode();
        self.events.data.call(&data);
    }

    pub fn set_disconnecting(&self, value: bool) {
        self.disconnecting.store(value, Ordering::SeqCst);
    }

    pub fn fail_next_send(&self) {
        self.fail_next_send.store(true, Ordering::SeqCst);
    }

    pub fn expect_block(&self, predicate: impl Fn(&HsmsBlock) -> bool) -> Option<HsmsBlock> {
        self.blocks.expect(predicate, TIMEOUT)
    }
}

impl Connection for MockHsmsConnection {
    fn enable(&self) {}

    fn disable(&self) {}

    fn send_data(&self, data: &[u8]) -> bool {
        if self.fail_next_send.swap(false, Ordering::SeqCst) {
            return false;
        }

        let mut buffer = self.buffer.lock().unwrap();
        buffer.extend_from_slice(data);
        while buffer.len() >= 4 {
            let length =
                u32::from_be_bytes([buffer[0], buffer[1], buffer[2], buffer[3]]) as usize + 4;
            if buffer.len() < length {
                break;
            }
            let block: Vec<u8> = buffer.drain(..length).collect();
            self.blocks
                .push(HsmsBlock::decode(&block).expect("valid HSMS block"));
        }
        true
    }

    fn connected(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }

    fn disconnecting(&self) -> bool {
        self.disconnecting.load(Ordering::SeqCst)
    }

    fn events(&self) -> &ConnectionEvents {
        &self.events
    }
}

/// Wait until `value()` returns `expected` (messages are handled on a background thread).
#[allow(dead_code)]
#[track_caller]
pub fn assert_eventually<T: PartialEq + std::fmt::Debug>(value: impl Fn() -> T, expected: T) {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let current = value();
        if current == expected {
            return;
        }
        if Instant::now() >= deadline {
            assert_eq!(current, expected);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}
