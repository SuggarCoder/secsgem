//! Port of test_common.py, test_common_event.py, test_common_callback.py,
//! test_common_codec_JIS8.py, common/test_block_send_info.py and common/test_byte_queue.py.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use secsgem::common::codec_jis_x_0201;
use secsgem::common::{
    is_windows, BlockSendInfo, ByteQueue, Callbacks, EventData, EventProducer, EventTarget,
};
use secsgem::secs::Value;

// ---------------------------------------------------------------------------------------------
// test_common.py
// ---------------------------------------------------------------------------------------------

#[test]
fn test_is_windows() {
    assert_eq!(is_windows(), cfg!(windows));
}

// ---------------------------------------------------------------------------------------------
// test_common_event.py
// ---------------------------------------------------------------------------------------------

/// Target recording all events (mock for Python target objects).
#[derive(Default)]
struct RecordingTarget {
    events: Mutex<Vec<(String, Option<Value>)>>,
}

impl EventTarget for RecordingTarget {
    fn on_event(&self, event: &str, data: &EventData) {
        self.events
            .lock()
            .unwrap()
            .push((event.to_string(), data.get("data").cloned()));
    }
}

#[test]
fn event_producer_constructor() {
    let producer = EventProducer::new();

    assert!(producer.names().is_empty());
    assert_eq!(producer.target_count(), 0);
}

#[test]
fn event_producer_add_event() {
    let producer = EventProducer::new();

    producer.register("test", |_| {});

    assert!(producer.contains("test"));
}

#[test]
fn event_producer_remove_event() {
    let producer = EventProducer::new();

    let id = producer.register("test", |_| {});

    assert!(producer.contains("test"));

    producer.unregister("test", id);

    assert!(!producer.contains("test"));
}

#[test]
fn event_producer_event_repr() {
    let producer = EventProducer::new();

    producer.register("test", |_| {});

    assert_eq!(
        format!("{:?}", producer.event("test")),
        "Event: 1 callbacks"
    );
    assert_eq!(format!("{producer:?}"), "EventProducer: [\"test\"]");
}

#[test]
fn event_producer_join_producers() {
    let producer1 = EventProducer::new();
    let producer2 = EventProducer::new();

    producer1.register("test1", |_| {});
    producer2.register("test2", |_| {});

    producer1.merge(&producer2);

    assert!(producer1.contains("test2"));
    assert!(producer1.contains("test1"));
}

#[test]
fn event_producer_add_target() {
    let producer = EventProducer::new();

    producer.add_target(Arc::new(RecordingTarget::default()));

    assert_eq!(producer.target_count(), 1);
}

#[test]
fn event_producer_remove_target() {
    let producer = EventProducer::new();

    let id = producer.add_target(Arc::new(RecordingTarget::default()));

    assert_eq!(producer.target_count(), 1);

    producer.remove_target(id);

    assert_eq!(producer.target_count(), 0);
}

#[test]
fn event_producer_join_producers_targets() {
    let producer1 = EventProducer::new();
    let producer2 = EventProducer::new();

    let c1 = Arc::new(RecordingTarget::default());
    let c2 = Arc::new(RecordingTarget::default());

    producer1.add_target(c1.clone());
    producer2.add_target(c2.clone());

    producer1.merge(&producer2);

    assert_eq!(producer1.target_count(), 2);

    // c2 receives the events of producer1
    producer1.fire("test", EventData::new());
    assert_eq!(c2.events.lock().unwrap().len(), 1);
    assert_eq!(c1.events.lock().unwrap().len(), 1);
}

#[test]
fn event_producer_fire() {
    let producer = EventProducer::new();

    let c1 = Arc::new(RecordingTarget::default());
    let c2 = Arc::new(RecordingTarget::default());
    producer.add_target(c1.clone());
    producer.add_target(c2.clone());

    let f1 = Arc::new(Mutex::new(Vec::new()));
    let f2 = Arc::new(Mutex::new(Vec::new()));
    for f in [f1.clone(), f2.clone()] {
        producer.register("test", move |data| {
            f.lock().unwrap().push(data.get("data").cloned())
        });
    }

    producer.fire("test", EventData::new().with("data", "dummydata"));

    let expected = Some(Value::from("dummydata"));
    assert_eq!(*f1.lock().unwrap(), vec![expected.clone()]);
    assert_eq!(*f2.lock().unwrap(), vec![expected.clone()]);
    assert_eq!(
        *c1.events.lock().unwrap(),
        vec![("test".to_string(), expected.clone())]
    );
    assert_eq!(
        *c2.events.lock().unwrap(),
        vec![("test".to_string(), expected)]
    );
}

// ---------------------------------------------------------------------------------------------
// test_common_callback.py
//
// Python's CallbackHandler (named single callbacks with target delegation) maps to the typed
// `Callbacks<T>` list in Rust, which supports multiple callbacks per list and no delegation.
// ---------------------------------------------------------------------------------------------

#[test]
fn callback_register_callback() {
    let callbacks: Callbacks<str> = Callbacks::default();

    callbacks.register(|_| {});

    assert_eq!(callbacks.len(), 1);
}

#[test]
fn callback_double_register_callback() {
    // Rust keeps all registered callbacks (Python replaces the previous one).
    let callbacks: Callbacks<str> = Callbacks::default();
    let calls = Arc::new(Mutex::new(Vec::new()));

    let c = calls.clone();
    callbacks.register(move |_| c.lock().unwrap().push("f1"));
    let c = calls.clone();
    callbacks.register(move |_| c.lock().unwrap().push("f2"));

    assert_eq!(callbacks.len(), 2);
    callbacks.call("data");
    assert_eq!(*calls.lock().unwrap(), vec!["f1", "f2"]);
}

#[test]
fn callback_unregister_callback() {
    let callbacks: Callbacks<str> = Callbacks::default();

    let id = callbacks.register(|_| {});

    assert_eq!(callbacks.len(), 1);

    callbacks.unregister(id);

    assert!(callbacks.is_empty());
}

#[test]
fn callback_unregister_unregistered_callback() {
    let callbacks: Callbacks<str> = Callbacks::default();

    callbacks.unregister(12345);

    assert!(callbacks.is_empty());
}

#[test]
fn callback_in_with_callback() {
    let callbacks: Callbacks<str> = Callbacks::default();

    callbacks.register(|_| {});

    assert!(!callbacks.is_empty());
}

#[test]
fn callback_not_in() {
    let callbacks: Callbacks<str> = Callbacks::default();

    assert!(callbacks.is_empty());
}

#[test]
fn callback_call_with_callback() {
    let callbacks: Callbacks<str> = Callbacks::default();
    let received = Arc::new(Mutex::new(Vec::new()));

    let r = received.clone();
    callbacks.register(move |data: &str| r.lock().unwrap().push(data.to_string()));

    callbacks.call("data");

    assert_eq!(*received.lock().unwrap(), vec!["data".to_string()]);
}

#[test]
fn callback_call_with_none() {
    let callbacks: Callbacks<str> = Callbacks::default();

    // calling without callbacks is a no-op
    callbacks.call("data");
}

#[test]
fn callback_iteration() {
    let callbacks: Callbacks<str> = Callbacks::default();
    let calls = Arc::new(AtomicUsize::new(0));

    for _ in 0..3 {
        let c = calls.clone();
        callbacks.register(move |_| {
            c.fetch_add(1, Ordering::SeqCst);
        });
    }

    callbacks.call("data");
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert_eq!(format!("{callbacks:?}"), "Callbacks: 3");
}

// ---------------------------------------------------------------------------------------------
// test_common_codec_JIS8.py
// ---------------------------------------------------------------------------------------------

fn char_map() -> Vec<(char, Vec<u8>)> {
    let mut map = vec![('\u{00A5}', b"\\".to_vec()), ('\u{203E}', b"~".to_vec())];

    for i in 0x00A1u32..0x00E0 {
        map.push((char::from_u32(i + 0xFEC0).unwrap(), vec![i as u8]));
    }

    map
}

#[test]
fn jis8_encode_text() {
    for (character, bytes) in char_map() {
        assert_eq!(
            codec_jis_x_0201::encode(&character.to_string()).unwrap(),
            bytes,
            "{character:?}"
        );
    }
}

#[test]
fn jis8_decode_text() {
    for (character, bytes) in char_map() {
        assert_eq!(
            codec_jis_x_0201::decode(&bytes),
            character.to_string(),
            "{bytes:?}"
        );
    }
}

#[test]
fn jis8_unknown_search() {
    // Python tests the codec registry search for an unknown codec name; the Rust equivalent is a
    // character without mapping.
    assert_eq!(codec_jis_x_0201::encode_char('\u{20AC}'), None);
    assert!(codec_jis_x_0201::encode("invalid\u{20AC}").is_err());
}

// ---------------------------------------------------------------------------------------------
// common/test_block_send_info.py
// ---------------------------------------------------------------------------------------------

#[test]
fn block_send_info_data() {
    let test_data = b"abcd";

    let block_send_info = BlockSendInfo::new(test_data.to_vec());
    assert_eq!(block_send_info.data(), test_data);
}

#[test]
fn block_send_info_failure_result() {
    let block_send_info = BlockSendInfo::new(b"abcd".to_vec());

    block_send_info.resolve(false);
    assert!(!block_send_info.wait());
}

#[test]
fn block_send_info_success_result() {
    let block_send_info = BlockSendInfo::new(b"abcd".to_vec());

    block_send_info.resolve(true);
    assert!(block_send_info.wait());
}

// ---------------------------------------------------------------------------------------------
// common/test_byte_queue.py
// ---------------------------------------------------------------------------------------------

#[test]
fn byte_queue_clear() {
    let queue = ByteQueue::new();

    assert_eq!(queue.len(), 0);

    queue.append(b"test");

    assert_eq!(queue.len(), 4);

    queue.clear();

    assert_eq!(queue.len(), 0);
}

#[test]
fn byte_queue_pop() {
    let queue = ByteQueue::new();
    queue.append(b"test");

    assert_eq!(queue.pop(1), b"t");
    assert_eq!(queue.pop(2), b"es");
    assert_eq!(queue.pop_byte(), Some(116));

    assert_eq!(queue.len(), 0);
}

#[test]
fn byte_queue_peek() {
    let queue = ByteQueue::new();
    queue.append(b"test");

    assert_eq!(queue.peek(1), b"t");
    assert_eq!(queue.peek(2), b"te");
    assert_eq!(queue.peek_byte(0), Some(116));

    assert_eq!(queue.len(), 4);
}

#[test]
fn byte_queue_wait_for_byte() {
    let queue = Arc::new(ByteQueue::new());

    let waiting = queue.clone();
    let thread = std::thread::spawn(move || waiting.wait_for(1, false, None));

    queue.append(b"test");

    let result = thread.join().unwrap();

    assert_eq!(result.as_deref(), Some(&b"t"[..]));
    assert_eq!(queue.len(), 3);
}

#[test]
fn byte_queue_wait_for_bytes() {
    let queue = Arc::new(ByteQueue::new());

    let waiting = queue.clone();
    let thread = std::thread::spawn(move || waiting.wait_for(2, false, None));

    queue.append(b"test");

    let result = thread.join().unwrap();

    assert_eq!(result.as_deref(), Some(&b"te"[..]));
    assert_eq!(queue.len(), 2);
}
