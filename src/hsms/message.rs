//! HSMS block and message.

use std::fmt;

use super::HsmsHeader;
use crate::common::{Header, Message};
use crate::{Error, Result};

/// HSMS data block (a complete HSMS message on the wire).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HsmsBlock {
    /// block header
    pub header: HsmsHeader,
    /// block data
    pub data: Vec<u8>,
}

impl HsmsBlock {
    /// Create a block.
    pub fn new(header: HsmsHeader, data: Vec<u8>) -> Self {
        Self { header, data }
    }

    /// Encode the block including the length prefix.
    pub fn encode(&self) -> Vec<u8> {
        let length = u32::try_from(HsmsHeader::LENGTH + self.data.len()).expect("block too large");
        let mut result = Vec::with_capacity(4 + length as usize);
        result.extend_from_slice(&length.to_be_bytes());
        result.extend_from_slice(&self.header.encode());
        result.extend_from_slice(&self.data);
        result
    }

    /// Decode a block including the length prefix.
    pub fn decode(data: &[u8]) -> Result<Self> {
        if data.len() < 4 + HsmsHeader::LENGTH {
            return Err(Error::value("HSMS block too short"));
        }
        let length = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize;
        if data.len() != length + 4 {
            return Err(Error::value(format!(
                "HSMS block length mismatch (expected {}, got {})",
                length + 4,
                data.len()
            )));
        }

        let header = HsmsHeader::decode(&data[4..4 + HsmsHeader::LENGTH])?;
        Ok(Self::new(header, data[4 + HsmsHeader::LENGTH..].to_vec()))
    }
}

/// HSMS message (always consists of exactly one block).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HsmsMessage {
    /// message header
    pub header: HsmsHeader,
    /// message data
    pub data: Vec<u8>,
}

impl HsmsMessage {
    /// Create a message.
    pub fn new(header: HsmsHeader, data: Vec<u8>) -> Self {
        Self { header, data }
    }

    /// Get the blocks of the message.
    pub fn blocks(&self) -> Vec<HsmsBlock> {
        vec![HsmsBlock::new(self.header, self.data.clone())]
    }

    /// Create the message from a block.
    pub fn from_block(block: HsmsBlock) -> Self {
        Self::new(block.header, block.data)
    }

    /// Message is always complete.
    pub fn complete(&self) -> bool {
        true
    }
}

impl From<HsmsMessage> for Message {
    fn from(message: HsmsMessage) -> Self {
        Message::new(Header::Hsms(message.header), message.data)
    }
}

impl fmt::Display for HsmsMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "'header': {} ", self.header)
    }
}
