//! Protocol base: state shared by all protocols, the [`Protocol`] trait and the dispatcher threads.

use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use super::helpers::{call_guarded, join_thread};
use super::{BlockSendInfo, ByteQueue, Connection, EventData, EventProducer, Message, Settings};
use crate::secs::StreamFunction;
use crate::Result;

/// Log target for communication logging.
pub const COMMUNICATION_LOG: &str = "secsgem::communication";

fn random_u32() -> u32 {
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default(),
    );
    hasher.finish() as u32
}

/// State shared by all protocol implementations.
pub struct ProtocolCore {
    settings: Arc<dyn Settings>,
    events: EventProducer,
    system_counter: AtomicU32,
    connection: OnceLock<Arc<dyn Connection>>,
    response_queues: Mutex<HashMap<u32, mpsc::Sender<Message>>>,
    receive_buffer: ByteQueue,
    send_queue: Mutex<VecDeque<Arc<BlockSendInfo>>>,
}

impl fmt::Debug for ProtocolCore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProtocolCore")
            .field("settings", &self.settings.name())
            .finish_non_exhaustive()
    }
}

impl ProtocolCore {
    /// Create the protocol state.
    pub fn new(settings: Arc<dyn Settings>) -> Self {
        Self {
            settings,
            events: EventProducer::new(),
            system_counter: AtomicU32::new(random_u32()),
            connection: OnceLock::new(),
            response_queues: Mutex::new(HashMap::new()),
            receive_buffer: ByteQueue::new(),
            send_queue: Mutex::new(VecDeque::new()),
        }
    }

    /// Protocol settings.
    pub fn settings(&self) -> &Arc<dyn Settings> {
        &self.settings
    }

    /// Protocol events (`connected`, `communicating`, `disconnected`, `message_received`).
    pub fn events(&self) -> &EventProducer {
        &self.events
    }

    /// Get the next system id.
    pub fn next_system_counter(&self) -> u32 {
        self.system_counter
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1)
    }

    /// Get the connection, creating it with `create` on first use.
    pub fn connection_or_init(
        &self,
        create: impl FnOnce() -> Arc<dyn Connection>,
    ) -> &Arc<dyn Connection> {
        self.connection.get_or_init(create)
    }

    /// Get the connection, if already created.
    pub fn connection(&self) -> Option<&Arc<dyn Connection>> {
        self.connection.get()
    }

    /// Buffer with received bytes.
    pub fn receive_buffer(&self) -> &ByteQueue {
        &self.receive_buffer
    }

    /// Create a queue receiving the response for a system id.
    pub fn create_response_queue(&self, system: u32) -> mpsc::Receiver<Message> {
        let (sender, receiver) = mpsc::channel();
        self.response_queues
            .lock()
            .expect("response queue lock")
            .insert(system, sender);
        receiver
    }

    /// Remove the response queue for a system id.
    pub fn remove_response_queue(&self, system: u32) {
        self.response_queues
            .lock()
            .expect("response queue lock")
            .remove(&system);
    }

    /// Check if somebody is waiting for a response with a system id.
    pub fn has_response_queue(&self, system: u32) -> bool {
        self.response_queues
            .lock()
            .expect("response queue lock")
            .contains_key(&system)
    }

    /// Pass a message to a waiting requester. Returns false if nobody waits for it.
    pub fn deliver_response(&self, message: &Message) -> bool {
        let queues = self.response_queues.lock().expect("response queue lock");
        match queues.get(&message.header.system()) {
            Some(sender) => {
                let _ = sender.send(message.clone());
                true
            }
            None => false,
        }
    }

    /// Wait for a response on a queue created with [`ProtocolCore::create_response_queue`] and remove the queue.
    pub fn wait_response(
        &self,
        system: u32,
        receiver: &mpsc::Receiver<Message>,
        timeout: f64,
    ) -> Option<Message> {
        let response = receiver
            .recv_timeout(Duration::from_secs_f64(timeout.max(0.0)))
            .ok();
        self.remove_response_queue(system);
        response
    }

    /// Add a block to the send queue.
    pub fn queue_send_block(&self, data: Vec<u8>) -> Arc<BlockSendInfo> {
        let info = Arc::new(BlockSendInfo::new(data));
        self.send_queue
            .lock()
            .expect("send queue lock")
            .push_back(info.clone());
        info
    }

    /// Get the next block from the send queue.
    pub fn next_send_block(&self) -> Option<Arc<BlockSendInfo>> {
        self.send_queue.lock().expect("send queue lock").pop_front()
    }

    /// Check if blocks are waiting to be sent.
    pub fn has_send_blocks(&self) -> bool {
        !self.send_queue.lock().expect("send queue lock").is_empty()
    }

    /// Fail all blocks waiting to be sent.
    pub fn fail_pending_sends(&self) {
        let pending: Vec<_> = self
            .send_queue
            .lock()
            .expect("send queue lock")
            .drain(..)
            .collect();
        for info in pending {
            info.resolve(false);
        }
    }

    /// Abort all waits for a response: dropping the senders makes every pending
    /// [`ProtocolCore::wait_response`] return `None` at once instead of after T3.
    /// Called when the connection is lost (a reply can never arrive on a closed connection).
    pub fn fail_pending_responses(&self) {
        self.response_queues
            .lock()
            .expect("response queue lock")
            .clear();
    }

    /// Fire the `message_received` event.
    pub fn fire_message_received(&self, message: Message) {
        self.events
            .fire("message_received", EventData::new().with_message(message));
    }
}

/// A SECS-II transport protocol (HSMS, SECS-I, ...).
pub trait Protocol: Send + Sync + 'static {
    /// Shared protocol state.
    fn core(&self) -> &ProtocolCore;

    /// Enable the protocol (and its connection).
    fn enable(&self);

    /// Disable the protocol (and its connection).
    fn disable(&self);

    /// Create a protocol specific message for a function.
    fn create_message_for_function(
        &self,
        function: &StreamFunction,
        system: u32,
    ) -> Result<Message>;

    /// Send a message to the remote. Returns true if successful.
    fn send_message(&self, message: &Message) -> bool;

    /// Data for serialization/debugging.
    fn serialize_data(&self) -> Vec<(&'static str, String)>;

    /// Access to the concrete type.
    fn as_any(&self) -> &dyn Any;

    /// Protocol settings.
    fn settings(&self) -> &Arc<dyn Settings> {
        self.core().settings()
    }

    /// Protocol events.
    fn events(&self) -> &EventProducer {
        self.core().events()
    }

    /// Get the next system id.
    fn get_next_system_counter(&self) -> u32 {
        self.core().next_system_counter()
    }

    /// Send a function and wait for the response (up to T3).
    fn send_and_waitfor_response(&self, function: &StreamFunction) -> Option<Message> {
        let system = self.get_next_system_counter();
        let receiver = self.core().create_response_queue(system);
        let message = match self.create_message_for_function(function, system) {
            Ok(message) => message,
            Err(err) => {
                log::error!("Encoding message failed: {err}");
                self.core().remove_response_queue(system);
                return None;
            }
        };

        log::info!(target: COMMUNICATION_LOG, "> {message}\n{function}");

        if !self.send_message(&message) {
            log::error!("Sending message failed");
            self.core().remove_response_queue(system);
            return None;
        }

        self.core()
            .wait_response(system, &receiver, self.settings().timeouts().t3)
    }

    /// Send a response function for a system id.
    fn send_response(&self, function: &StreamFunction, system: u32) -> bool {
        let message = match self.create_message_for_function(function, system) {
            Ok(message) => message,
            Err(err) => {
                log::error!("Encoding message failed: {err}");
                return false;
            }
        };
        log::info!(target: COMMUNICATION_LOG, "> {message}\n{function}");
        self.send_message(&message)
    }

    /// Send a function without waiting for a response.
    fn send_stream_function(&self, function: &StreamFunction) -> bool {
        let message =
            match self.create_message_for_function(function, self.get_next_system_counter()) {
                Ok(message) => message,
                Err(err) => {
                    log::error!("Encoding message failed: {err}");
                    return false;
                }
            };
        log::info!(target: COMMUNICATION_LOG, "> {message}\n{function}");
        self.send_message(&message)
    }
}

impl fmt::Debug for dyn Protocol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Protocol {:?}", self.serialize_data())
    }
}

#[derive(Default)]
struct Trigger {
    flag: Mutex<bool>,
    condition: Condvar,
}

impl Trigger {
    fn set(&self) {
        *self.flag.lock().expect("trigger lock") = true;
        self.condition.notify_all();
    }

    fn wait(&self) {
        let mut flag = self.flag.lock().expect("trigger lock");
        while !*flag {
            flag = self.condition.wait(flag).expect("trigger lock");
        }
        *flag = false;
    }
}

struct Run<B> {
    stop: AtomicBool,
    receiver_trigger: Trigger,
    dispatcher_trigger: Trigger,
    queue: Mutex<VecDeque<B>>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

/// Receiver and dispatcher threads of a protocol.
///
/// The receiver thread processes the send queue and the receive buffer whenever triggered, the
/// dispatcher thread hands received blocks to the protocol, so slow message handlers don't block
/// the communication.
pub struct ProtocolDispatcher<B: Send + 'static> {
    run: Mutex<Option<Arc<Run<B>>>>,
}

impl<B: Send + 'static> Default for ProtocolDispatcher<B> {
    fn default() -> Self {
        Self {
            run: Mutex::new(None),
        }
    }
}

impl<B: Send + 'static> fmt::Debug for ProtocolDispatcher<B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ProtocolDispatcher(running: {})", self.is_running())
    }
}

impl<B: Send + 'static> ProtocolDispatcher<B> {
    /// Create a stopped dispatcher.
    pub fn new() -> Self {
        Self::default()
    }

    /// Start the threads.
    pub fn start(
        &self,
        settings: &dyn Settings,
        receiver: impl Fn() + Send + 'static,
        dispatcher: impl Fn(B) + Send + 'static,
    ) {
        self.stop();

        let run = Arc::new(Run {
            stop: AtomicBool::new(false),
            receiver_trigger: Trigger::default(),
            dispatcher_trigger: Trigger::default(),
            queue: Mutex::new(VecDeque::new()),
            threads: Mutex::new(Vec::new()),
        });

        let receiver_run = run.clone();
        let receiver_thread = thread::Builder::new()
            .name(settings.generate_thread_name("protocol_receiver"))
            .spawn(move || {
                while !receiver_run.stop.load(Ordering::SeqCst) {
                    receiver_run.receiver_trigger.wait();
                    if receiver_run.stop.load(Ordering::SeqCst) {
                        break;
                    }
                    call_guarded("protocol receiver", &receiver);
                }
            });

        let dispatcher_run = run.clone();
        let dispatcher_thread = thread::Builder::new()
            .name(settings.generate_thread_name("protocol_dispatcher"))
            .spawn(move || {
                while !dispatcher_run.stop.load(Ordering::SeqCst) {
                    dispatcher_run.dispatcher_trigger.wait();
                    loop {
                        if dispatcher_run.stop.load(Ordering::SeqCst) {
                            return;
                        }
                        let block = dispatcher_run
                            .queue
                            .lock()
                            .expect("dispatch queue lock")
                            .pop_front();
                        let Some(block) = block else {
                            break;
                        };
                        call_guarded("protocol dispatcher", || dispatcher(block));
                    }
                }
            });

        {
            let mut threads = run.threads.lock().expect("threads lock");
            for spawned in [receiver_thread, dispatcher_thread] {
                match spawned {
                    Ok(handle) => threads.push(handle),
                    Err(err) => log::error!("failed to start protocol thread: {err}"),
                }
            }
        }

        // process data that was received before the threads were started
        run.receiver_trigger.set();

        *self.run.lock().expect("run lock") = Some(run);
    }

    /// Stop the threads.
    pub fn stop(&self) {
        let run = self.run.lock().expect("run lock").take();
        let Some(run) = run else {
            return;
        };

        run.stop.store(true, Ordering::SeqCst);
        run.receiver_trigger.set();
        run.dispatcher_trigger.set();

        let threads: Vec<_> = run
            .threads
            .lock()
            .expect("threads lock")
            .drain(..)
            .collect();
        for handle in threads {
            join_thread(handle);
        }
    }

    /// Check if the threads are running.
    pub fn is_running(&self) -> bool {
        self.run.lock().expect("run lock").is_some()
    }

    /// Check if the threads are not running or about to stop.
    pub fn is_stopping(&self) -> bool {
        self.run
            .lock()
            .expect("run lock")
            .as_ref()
            .is_none_or(|run| run.stop.load(Ordering::SeqCst))
    }

    /// Trigger the receiver thread.
    pub fn trigger_receiver(&self) {
        if let Some(run) = self.run.lock().expect("run lock").as_ref() {
            run.receiver_trigger.set();
        }
    }

    /// Queue a received block for dispatching.
    pub fn queue_block(&self, block: B) {
        if let Some(run) = self.run.lock().expect("run lock").as_ref() {
            run.queue
                .lock()
                .expect("dispatch queue lock")
                .push_back(block);
            run.dispatcher_trigger.set();
        }
    }
}

/// Wait for data in the receive buffer, aborting when the dispatcher is stopped.
pub(crate) fn wait_for_data<B: Send + 'static>(
    buffer: &ByteQueue,
    dispatcher: &ProtocolDispatcher<B>,
    size: usize,
    peek: bool,
) -> Option<Vec<u8>> {
    loop {
        if let Some(data) = buffer.wait_for(size, peek, Some(Duration::from_millis(200))) {
            return Some(data);
        }
        if dispatcher.is_stopping() {
            return None;
        }
    }
}
