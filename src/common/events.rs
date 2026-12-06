//! Event handling.
//!
//! An [`EventProducer`] manages named events. Callbacks can be registered for a single event, targets
//! receive all events.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::common::Message;
use crate::secs::Value;

/// Identifier of a registered callback, used for unregistering.
pub type CallbackId = usize;

/// Callback called when an event is fired.
pub type EventCallback = Arc<dyn Fn(&EventData) + Send + Sync>;

static NEXT_CALLBACK_ID: AtomicUsize = AtomicUsize::new(1);

fn next_id() -> CallbackId {
    NEXT_CALLBACK_ID.fetch_add(1, Ordering::Relaxed)
}

/// Data passed with an event.
#[derive(Clone, Debug, Default)]
pub struct EventData {
    fields: Vec<(String, Value)>,
    message: Option<Message>,
}

impl EventData {
    /// Create empty event data.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a field.
    pub fn with(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.fields.push((key.to_string(), value.into()));
        self
    }

    /// Add a message.
    pub fn with_message(mut self, message: Message) -> Self {
        self.message = Some(message);
        self
    }

    /// Get a field.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.fields.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// Get all fields.
    pub fn fields(&self) -> &[(String, Value)] {
        &self.fields
    }

    /// Get the message passed with the event.
    pub fn message(&self) -> Option<&Message> {
        self.message.as_ref()
    }
}

/// Callbacks for a single event.
#[derive(Default)]
pub struct Event {
    callbacks: Mutex<Vec<(CallbackId, EventCallback)>>,
}

impl Event {
    /// Create an event without callbacks.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a callback.
    pub fn register(&self, callback: impl Fn(&EventData) + Send + Sync + 'static) -> CallbackId {
        self.register_arc(Arc::new(callback))
    }

    /// Register a shared callback.
    pub fn register_arc(&self, callback: EventCallback) -> CallbackId {
        let id = next_id();
        self.callbacks
            .lock()
            .expect("event lock")
            .push((id, callback));
        id
    }

    /// Unregister a callback.
    pub fn unregister(&self, id: CallbackId) {
        self.callbacks
            .lock()
            .expect("event lock")
            .retain(|(i, _)| *i != id);
    }

    /// Call all callbacks.
    pub fn fire(&self, data: &EventData) {
        let callbacks: Vec<EventCallback> = self
            .callbacks
            .lock()
            .expect("event lock")
            .iter()
            .map(|(_, cb)| cb.clone())
            .collect();

        for callback in callbacks {
            callback(data);
        }
    }

    /// Number of callbacks.
    pub fn len(&self) -> usize {
        self.callbacks.lock().expect("event lock").len()
    }

    /// Check if no callbacks are registered.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn callbacks(&self) -> Vec<EventCallback> {
        self.callbacks
            .lock()
            .expect("event lock")
            .iter()
            .map(|(_, cb)| cb.clone())
            .collect()
    }
}

impl fmt::Debug for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Event: {} callbacks", self.len())
    }
}

/// Object receiving all events of a producer.
pub trait EventTarget: Send + Sync {
    /// Called for every event fired by the producer.
    fn on_event(&self, event: &str, data: &EventData);
}

impl<F: Fn(&str, &EventData) + Send + Sync> EventTarget for F {
    fn on_event(&self, event: &str, data: &EventData) {
        self(event, data);
    }
}

/// Manages named events and their consumers.
#[derive(Default)]
pub struct EventProducer {
    events: Mutex<BTreeMap<String, Arc<Event>>>,
    targets: Mutex<Vec<(CallbackId, Arc<dyn EventTarget>)>>,
}

impl EventProducer {
    /// Create an event producer.
    pub fn new() -> Self {
        Self::default()
    }

    /// Get an event by name, creating it if required.
    pub fn event(&self, name: &str) -> Arc<Event> {
        self.events
            .lock()
            .expect("producer lock")
            .entry(name.to_string())
            .or_default()
            .clone()
    }

    /// Register a callback for an event.
    pub fn register(
        &self,
        name: &str,
        callback: impl Fn(&EventData) + Send + Sync + 'static,
    ) -> CallbackId {
        self.event(name).register(callback)
    }

    /// Unregister a callback from an event.
    pub fn unregister(&self, name: &str, id: CallbackId) {
        self.event(name).unregister(id);
    }

    /// Add a target receiving all events.
    pub fn add_target(&self, target: Arc<dyn EventTarget>) -> CallbackId {
        let id = next_id();
        self.targets
            .lock()
            .expect("producer lock")
            .push((id, target));
        id
    }

    /// Remove a target.
    pub fn remove_target(&self, id: CallbackId) {
        self.targets
            .lock()
            .expect("producer lock")
            .retain(|(i, _)| *i != id);
    }

    /// Number of targets.
    pub fn target_count(&self) -> usize {
        self.targets.lock().expect("producer lock").len()
    }

    /// Fire an event, calling all targets and registered callbacks.
    pub fn fire(&self, name: &str, data: EventData) {
        let targets: Vec<Arc<dyn EventTarget>> = self
            .targets
            .lock()
            .expect("producer lock")
            .iter()
            .map(|(_, t)| t.clone())
            .collect();

        for target in targets {
            target.on_event(name, &data);
        }

        let event = self
            .events
            .lock()
            .expect("producer lock")
            .get(name)
            .cloned();
        if let Some(event) = event {
            event.fire(&data);
        }
    }

    /// Check if callbacks are registered for an event.
    pub fn contains(&self, name: &str) -> bool {
        self.events
            .lock()
            .expect("producer lock")
            .get(name)
            .is_some_and(|e| !e.is_empty())
    }

    /// Names of the events with registered callbacks.
    pub fn names(&self) -> Vec<String> {
        self.events
            .lock()
            .expect("producer lock")
            .iter()
            .filter(|(_, e)| !e.is_empty())
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// Add the callbacks and targets of another producer to this one.
    pub fn merge(&self, other: &EventProducer) {
        let other_events: Vec<(String, Arc<Event>)> = other
            .events
            .lock()
            .expect("producer lock")
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();

        for (name, event) in other_events {
            let target = self.event(&name);
            for callback in event.callbacks() {
                target.register_arc(callback);
            }
        }

        let other_targets: Vec<Arc<dyn EventTarget>> = other
            .targets
            .lock()
            .expect("producer lock")
            .iter()
            .map(|(_, t)| t.clone())
            .collect();
        for target in other_targets {
            self.add_target(target);
        }
    }
}

impl fmt::Debug for EventProducer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "EventProducer: {:?}", self.names())
    }
}

/// Callback taking typed data.
pub type TypedCallback<T> = Arc<dyn Fn(&T) + Send + Sync>;

/// List of typed callbacks, used for connection events.
pub struct Callbacks<T: ?Sized> {
    callbacks: Mutex<Vec<(CallbackId, TypedCallback<T>)>>,
}

impl<T: ?Sized> Default for Callbacks<T> {
    fn default() -> Self {
        Self {
            callbacks: Mutex::new(Vec::new()),
        }
    }
}

impl<T: ?Sized> Callbacks<T> {
    /// Register a callback.
    pub fn register(&self, callback: impl Fn(&T) + Send + Sync + 'static) -> CallbackId {
        let id = next_id();
        self.callbacks
            .lock()
            .expect("callbacks lock")
            .push((id, Arc::new(callback)));
        id
    }

    /// Unregister a callback.
    pub fn unregister(&self, id: CallbackId) {
        self.callbacks
            .lock()
            .expect("callbacks lock")
            .retain(|(i, _)| *i != id);
    }

    /// Call all callbacks.
    pub fn call(&self, data: &T) {
        let callbacks: Vec<_> = self
            .callbacks
            .lock()
            .expect("callbacks lock")
            .iter()
            .map(|(_, cb)| cb.clone())
            .collect();
        for callback in callbacks {
            callback(data);
        }
    }

    /// Number of callbacks.
    pub fn len(&self) -> usize {
        self.callbacks.lock().expect("callbacks lock").len()
    }

    /// Check if no callbacks are registered.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl<T: ?Sized> fmt::Debug for Callbacks<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Callbacks: {}", self.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn add_remove_event() {
        let producer = EventProducer::new();
        let id = producer.register("test", |_| {});
        assert!(producer.contains("test"));
        producer.unregister("test", id);
        assert!(!producer.contains("test"));
    }

    #[test]
    fn merge_producers() {
        let producer1 = EventProducer::new();
        let producer2 = EventProducer::new();
        producer1.register("test1", |_| {});
        producer2.register("test2", |_| {});
        producer2.add_target(Arc::new(|_: &str, _: &EventData| {}));
        producer1.merge(&producer2);
        assert!(producer1.contains("test2"));
        assert_eq!(producer1.target_count(), 1);
    }

    #[test]
    fn fire_calls_callbacks_and_targets() {
        let producer = EventProducer::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let target_calls = Arc::new(Mutex::new(Vec::new()));

        for _ in 0..2 {
            let calls = calls.clone();
            producer.register("test", move |data| {
                assert_eq!(data.get("value"), Some(&Value::from("dummydata")));
                calls.fetch_add(1, Ordering::SeqCst);
            });
        }
        {
            let target_calls = target_calls.clone();
            producer.add_target(Arc::new(move |name: &str, _: &EventData| {
                target_calls.lock().unwrap().push(name.to_string());
            }));
        }

        producer.fire("test", EventData::new().with("value", "dummydata"));

        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(*target_calls.lock().unwrap(), vec!["test".to_string()]);
    }
}
