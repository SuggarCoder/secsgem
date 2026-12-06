//! Helper to track the send result of a block across threads.

use std::sync::{Condvar, Mutex};

/// Result of sending a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockSendResult {
    /// block not sent yet
    NotSent,
    /// block sent successfully
    SentOk,
    /// sending block failed
    SentError,
}

/// Container for a block to send, allowing to wait for the send result.
#[derive(Debug)]
pub struct BlockSendInfo {
    data: Vec<u8>,
    result: Mutex<BlockSendResult>,
    condition: Condvar,
}

impl BlockSendInfo {
    /// Create a send info for data.
    pub fn new(data: Vec<u8>) -> Self {
        Self {
            data,
            result: Mutex::new(BlockSendResult::NotSent),
            condition: Condvar::new(),
        }
    }

    /// Get the data to send.
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Resolve with a send result.
    pub fn resolve(&self, result: bool) {
        let mut guard = self.result.lock().expect("send info lock");
        *guard = if result {
            BlockSendResult::SentOk
        } else {
            BlockSendResult::SentError
        };
        self.condition.notify_all();
    }

    /// Wait until the block was sent and return the result.
    pub fn wait(&self) -> bool {
        let mut guard = self.result.lock().expect("send info lock");
        while *guard == BlockSendResult::NotSent {
            guard = self.condition.wait(guard).expect("send info lock");
        }
        *guard == BlockSendResult::SentOk
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn resolve_from_other_thread() {
        let info = Arc::new(BlockSendInfo::new(b"abc".to_vec()));
        let other = info.clone();
        let handle = std::thread::spawn(move || other.resolve(true));
        assert!(info.wait());
        assert_eq!(info.data(), b"abc");
        handle.join().unwrap();

        let failed = BlockSendInfo::new(Vec::new());
        failed.resolve(false);
        assert!(!failed.wait());
    }
}
