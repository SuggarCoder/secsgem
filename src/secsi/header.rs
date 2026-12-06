//! SECS-I block header.

use std::fmt;

use crate::{Error, Result};

/// SECS-I block header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SecsIHeader {
    /// system bytes (message id)
    pub system: u32,
    /// device id (15 bit)
    pub device_id: u16,
    /// stream
    pub stream: u8,
    /// function
    pub function: u8,
    /// block number (15 bit)
    pub block: u16,
    /// message sent from equipment (R-bit)
    pub from_equipment: bool,
    /// W-bit
    pub require_response: bool,
    /// last block of the message (E-bit)
    pub last_block: bool,
}

impl SecsIHeader {
    /// Length of an encoded header.
    pub const LENGTH: usize = 10;

    /// Create a header with default flags (block 0, from host, no response, last block).
    pub fn new(system: u32, device_id: u16) -> Self {
        Self {
            system,
            device_id,
            stream: 0,
            function: 0,
            block: 0,
            from_equipment: false,
            require_response: false,
            last_block: true,
        }
    }

    /// Set stream and function.
    pub fn with_stream_function(mut self, stream: u8, function: u8) -> Self {
        self.stream = stream;
        self.function = function;
        self
    }

    /// Set the response required flag.
    pub fn with_require_response(mut self, require_response: bool) -> Self {
        self.require_response = require_response;
        self
    }

    /// Set the from equipment flag.
    pub fn with_from_equipment(mut self, from_equipment: bool) -> Self {
        self.from_equipment = from_equipment;
        self
    }

    /// Set block number and last block flag.
    pub fn with_block(mut self, block: u16, last_block: bool) -> Self {
        self.block = block;
        self.last_block = last_block;
        self
    }

    /// Encode the header.
    ///
    /// ```
    /// use secsgem::secsi::SecsIHeader;
    /// let header = SecsIHeader::new(2, 100);
    /// assert_eq!(secsgem::common::format_hex(&header.encode()), "00:64:00:00:80:00:00:00:00:02");
    /// ```
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let mut device_id = self.device_id & 0x7FFF;
        if self.from_equipment {
            device_id |= 0x8000;
        }
        let mut stream = self.stream & 0x7F;
        if self.require_response {
            stream |= 0x80;
        }
        let mut block = self.block & 0x7FFF;
        if self.last_block {
            block |= 0x8000;
        }

        let mut result = [0u8; Self::LENGTH];
        result[0..2].copy_from_slice(&device_id.to_be_bytes());
        result[2] = stream;
        result[3] = self.function;
        result[4..6].copy_from_slice(&block.to_be_bytes());
        result[6..10].copy_from_slice(&self.system.to_be_bytes());
        result
    }

    /// Decode a header.
    pub fn decode(data: &[u8]) -> Result<Self> {
        if data.len() != Self::LENGTH {
            return Err(Error::value(format!(
                "SECS-I header requires {} bytes, got {}",
                Self::LENGTH,
                data.len()
            )));
        }

        let device_id = u16::from_be_bytes([data[0], data[1]]);
        let block = u16::from_be_bytes([data[4], data[5]]);

        Ok(Self {
            system: u32::from_be_bytes([data[6], data[7], data[8], data[9]]),
            device_id: device_id & 0x7FFF,
            stream: data[2] & 0x7F,
            function: data[3],
            block: block & 0x7FFF,
            from_equipment: device_id & 0x8000 != 0,
            require_response: data[2] & 0x80 != 0,
            last_block: block & 0x8000 != 0,
        })
    }
}

fn py_bool(value: bool) -> &'static str {
    if value {
        "True"
    } else {
        "False"
    }
}

impl fmt::Display for SecsIHeader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{{device_id:0x{:04x}, stream:{:02}, function:{:02}, system:0x{:08x}, block:0x{:04x}, from_host:{}, require_response:{}, last_block:{}}}",
            self.device_id,
            self.stream,
            self.function,
            self.system,
            self.block,
            py_bool(self.from_equipment),
            py_bool(self.require_response),
            py_bool(self.last_block)
        )
    }
}
