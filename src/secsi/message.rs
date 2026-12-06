//! SECS-I block and message.

use std::fmt;

use super::SecsIHeader;
use crate::common::{Header, Message};
use crate::{Error, Result};

/// SECS-I data block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecsIBlock {
    /// block header
    pub header: SecsIHeader,
    /// block data (up to 244 bytes)
    pub data: Vec<u8>,
}

impl SecsIBlock {
    /// Create a block.
    pub fn new(header: SecsIHeader, data: Vec<u8>) -> Self {
        Self { header, data }
    }

    /// Calculate the checksum of the block.
    pub fn checksum(&self) -> u16 {
        self.header
            .encode()
            .iter()
            .chain(self.data.iter())
            .fold(0u16, |sum, byte| sum.wrapping_add(u16::from(*byte)))
    }

    /// Encode the block including length byte and checksum.
    pub fn encode(&self) -> Vec<u8> {
        let length =
            u8::try_from(SecsIHeader::LENGTH + self.data.len()).expect("SECS-I block too large");
        let mut result = Vec::with_capacity(usize::from(length) + 3);
        result.push(length);
        result.extend_from_slice(&self.header.encode());
        result.extend_from_slice(&self.data);
        result.extend_from_slice(&self.checksum().to_be_bytes());
        result
    }

    /// Decode a block. Returns `Ok(None)` if the checksum doesn't match.
    pub fn decode(data: &[u8]) -> Result<Option<Self>> {
        let Some(&length) = data.first() else {
            return Err(Error::value("SECS-I block without data"));
        };
        let length = usize::from(length);
        if length < SecsIHeader::LENGTH || data.len() != length + 3 {
            return Err(Error::value(format!(
                "SECS-I block length mismatch (expected {}, got {})",
                length + 3,
                data.len()
            )));
        }

        let header = SecsIHeader::decode(&data[1..=SecsIHeader::LENGTH])?;
        let block = Self::new(header, data[1 + SecsIHeader::LENGTH..=length].to_vec());
        let checksum = u16::from_be_bytes([data[length + 1], data[length + 2]]);

        if block.checksum() != checksum {
            return Ok(None);
        }

        Ok(Some(block))
    }
}

/// SECS-I message consisting of one or more blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecsIMessage {
    blocks: Vec<SecsIBlock>,
}

impl SecsIMessage {
    /// Maximum data size of a block.
    pub const BLOCK_SIZE: usize = 244;

    /// Create a message, splitting the data into blocks.
    pub fn new(header: SecsIHeader, data: &[u8]) -> Self {
        let chunks: Vec<&[u8]> = if data.is_empty() {
            vec![data]
        } else {
            data.chunks(Self::BLOCK_SIZE).collect()
        };

        let count = chunks.len();
        let blocks = chunks
            .into_iter()
            .enumerate()
            .map(|(index, chunk)| {
                let block_header = header.with_block(
                    u16::try_from(index + 1).unwrap_or(u16::MAX),
                    index + 1 == count,
                );
                SecsIBlock::new(block_header, chunk.to_vec())
            })
            .collect();

        Self { blocks }
    }

    /// Create an (incomplete) message from a received block.
    pub fn from_block(block: SecsIBlock) -> Self {
        Self {
            blocks: vec![block],
        }
    }

    /// Add a received block.
    pub fn add_block(&mut self, block: SecsIBlock) {
        self.blocks.push(block);
    }

    /// Get the blocks.
    pub fn blocks(&self) -> &[SecsIBlock] {
        &self.blocks
    }

    /// Get the header (of the last block).
    pub fn header(&self) -> SecsIHeader {
        self.blocks.last().expect("message has blocks").header
    }

    /// Get the joined data of all blocks.
    pub fn data(&self) -> Vec<u8> {
        self.blocks
            .iter()
            .flat_map(|b| b.data.iter().copied())
            .collect()
    }

    /// Check if the last block was received.
    pub fn complete(&self) -> bool {
        self.blocks.last().is_some_and(|b| b.header.last_block)
    }
}

impl From<SecsIMessage> for Message {
    fn from(message: SecsIMessage) -> Self {
        Message::new(Header::SecsI(message.header()), message.data())
    }
}

impl fmt::Display for SecsIMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "'header': {} ", self.header())
    }
}
