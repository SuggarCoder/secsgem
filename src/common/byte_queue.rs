//! Thread safe FIFO queue for bytes.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// FIFO for queuing and retrieving bytes across threads.
#[derive(Debug, Default)]
pub struct ByteQueue {
    buffer: Mutex<VecDeque<u8>>,
    condition: Condvar,
}

impl ByteQueue {
    /// Create an empty queue.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add bytes to the end of the queue.
    pub fn append(&self, data: &[u8]) {
        let mut buffer = self.buffer.lock().expect("byte queue lock");
        buffer.extend(data);
        self.condition.notify_all();
    }

    /// Remove and return up to `size` bytes from the beginning of the queue.
    pub fn pop(&self, size: usize) -> Vec<u8> {
        let mut buffer = self.buffer.lock().expect("byte queue lock");
        let size = size.min(buffer.len());
        buffer.drain(..size).collect()
    }

    /// Remove and return a single byte from the beginning of the queue.
    pub fn pop_byte(&self) -> Option<u8> {
        self.buffer.lock().expect("byte queue lock").pop_front()
    }

    /// Get up to `size` bytes from the beginning of the queue without removing them.
    pub fn peek(&self, size: usize) -> Vec<u8> {
        self.buffer
            .lock()
            .expect("byte queue lock")
            .iter()
            .take(size)
            .copied()
            .collect()
    }

    /// Get a single byte at a position without removing it.
    pub fn peek_byte(&self, position: usize) -> Option<u8> {
        self.buffer
            .lock()
            .expect("byte queue lock")
            .get(position)
            .copied()
    }

    /// Remove all bytes.
    pub fn clear(&self) {
        self.buffer.lock().expect("byte queue lock").clear();
    }

    /// Number of bytes in the queue.
    pub fn len(&self) -> usize {
        self.buffer.lock().expect("byte queue lock").len()
    }

    /// Check if the queue is empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Wait until `size` bytes are available, then return (and remove unless `peek`) them.
    ///
    /// Returns `None` if the timeout elapsed first. A timeout of `None` waits forever.
    pub fn wait_for(&self, size: usize, peek: bool, timeout: Option<Duration>) -> Option<Vec<u8>> {
        let deadline = timeout.map(|t| Instant::now() + t);
        let mut buffer = self.buffer.lock().expect("byte queue lock");

        while buffer.len() < size {
            match deadline {
                None => buffer = self.condition.wait(buffer).expect("byte queue lock"),
                Some(deadline) => {
                    let now = Instant::now();
                    if now >= deadline {
                        return None;
                    }
                    buffer = self
                        .condition
                        .wait_timeout(buffer, deadline - now)
                        .expect("byte queue lock")
                        .0;
                }
            }
        }

        if peek {
            Some(buffer.iter().take(size).copied().collect())
        } else {
            Some(buffer.drain(..size).collect())
        }
    }

    /// Wait until a byte is available, then return (and remove unless `peek`) it.
    pub fn wait_for_byte(&self, peek: bool, timeout: Option<Duration>) -> Option<u8> {
        self.wait_for(1, peek, timeout).map(|data| data[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn append_pop_peek() {
        let queue = ByteQueue::new();
        queue.append(b"\x01\x02\x03");
        assert_eq!(queue.len(), 3);
        assert_eq!(queue.peek(2), vec![1, 2]);
        assert_eq!(queue.peek_byte(2), Some(3));
        assert_eq!(queue.pop(2), vec![1, 2]);
        assert_eq!(queue.pop_byte(), Some(3));
        assert!(queue.is_empty());
    }

    #[test]
    fn wait_for_data_from_other_thread() {
        let queue = Arc::new(ByteQueue::new());
        let producer = queue.clone();
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            producer.append(b"\x01\x02");
        });
        assert_eq!(queue.wait_for(2, true, None), Some(vec![1, 2]));
        assert_eq!(queue.wait_for_byte(false, None), Some(1));
        handle.join().unwrap();
        assert_eq!(
            queue.wait_for(5, false, Some(Duration::from_millis(10))),
            None
        );
    }
}
