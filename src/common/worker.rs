//! Background worker processing items in order.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use super::helpers::call_guarded;

/// Time an idle worker thread waits for new items before it ends.
const IDLE_TIMEOUT: Duration = Duration::from_secs(10);

struct State<T> {
    queue: VecDeque<T>,
    running: bool,
}

struct Shared<T> {
    state: Mutex<State<T>>,
    condition: Condvar,
    handler: Box<dyn Fn(T) + Send + Sync>,
    name: String,
}

/// Processes items one after another on a background thread, in the order they were pushed.
///
/// The thread is started when an item is pushed and ends after it was idle for a while.
pub(crate) struct Worker<T: Send + 'static> {
    shared: Arc<Shared<T>>,
}

impl<T: Send + 'static> Worker<T> {
    /// Create a worker calling `handler` for each item.
    pub(crate) fn new(name: String, handler: impl Fn(T) + Send + Sync + 'static) -> Self {
        Self {
            shared: Arc::new(Shared {
                state: Mutex::new(State {
                    queue: VecDeque::new(),
                    running: false,
                }),
                condition: Condvar::new(),
                handler: Box::new(handler),
                name,
            }),
        }
    }

    /// Queue an item for processing.
    pub(crate) fn push(&self, item: T) {
        let mut state = self.shared.state.lock().expect("worker lock");
        state.queue.push_back(item);
        if state.running {
            self.shared.condition.notify_one();
            return;
        }

        state.running = true;
        let shared = self.shared.clone();
        let spawned = std::thread::Builder::new()
            .name(self.shared.name.clone())
            .spawn(move || Self::run(&shared));
        if let Err(err) = spawned {
            state.running = false;
            log::error!("failed to start worker thread {}: {err}", self.shared.name);
        }
    }

    fn run(shared: &Shared<T>) {
        loop {
            let item = {
                let mut state = shared.state.lock().expect("worker lock");
                loop {
                    if let Some(item) = state.queue.pop_front() {
                        break item;
                    }
                    let (guard, timeout) = shared
                        .condition
                        .wait_timeout(state, IDLE_TIMEOUT)
                        .expect("worker lock");
                    state = guard;
                    if timeout.timed_out() && state.queue.is_empty() {
                        state.running = false;
                        return;
                    }
                }
            };
            call_guarded(&shared.name, || (shared.handler)(item));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn processes_in_order() {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let worker = Worker::new("test".to_string(), move |i: u32| {
            if i == 0 {
                std::thread::sleep(Duration::from_millis(50));
            }
            tx.lock().unwrap().send(i).unwrap();
        });
        for i in 0..100 {
            worker.push(i);
        }
        let received: Vec<u32> = (0..100)
            .map(|_| rx.recv_timeout(Duration::from_secs(5)).unwrap())
            .collect();
        assert_eq!(received, (0..100).collect::<Vec<_>>());
    }

    #[test]
    fn survives_panics() {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let worker = Worker::new("test".to_string(), move |i: u32| {
            assert_ne!(i, 1, "test panic");
            tx.lock().unwrap().send(i).unwrap();
        });
        worker.push(1);
        worker.push(2);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), 2);
    }
}
