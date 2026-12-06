//! Protocol independent message and header representation.

use std::fmt;

use crate::hsms::HsmsHeader;
use crate::secsi::SecsIHeader;

/// Protocol independent header, used for tests and custom protocols.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GenericHeader {
    /// system bytes (message id)
    pub system: u32,
    /// device id
    pub device_id: u16,
    /// stream
    pub stream: u8,
    /// function
    pub function: u8,
    /// response required (W-bit)
    pub require_response: bool,
}

impl GenericHeader {
    /// Create a generic header.
    pub fn new(
        system: u32,
        device_id: u16,
        stream: u8,
        function: u8,
        require_response: bool,
    ) -> Self {
        Self {
            system,
            device_id,
            stream,
            function,
            require_response,
        }
    }
}

/// Header of a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Header {
    /// HSMS header
    Hsms(HsmsHeader),
    /// SECS-I header
    SecsI(SecsIHeader),
    /// Protocol independent header
    Generic(GenericHeader),
}

impl Header {
    /// System bytes.
    pub fn system(&self) -> u32 {
        match self {
            Header::Hsms(h) => h.system,
            Header::SecsI(h) => h.system,
            Header::Generic(h) => h.system,
        }
    }

    /// Device id.
    pub fn device_id(&self) -> u16 {
        match self {
            Header::Hsms(h) => h.device_id,
            Header::SecsI(h) => h.device_id,
            Header::Generic(h) => h.device_id,
        }
    }

    /// Stream.
    pub fn stream(&self) -> u8 {
        match self {
            Header::Hsms(h) => h.stream,
            Header::SecsI(h) => h.stream,
            Header::Generic(h) => h.stream,
        }
    }

    /// Function.
    pub fn function(&self) -> u8 {
        match self {
            Header::Hsms(h) => h.function,
            Header::SecsI(h) => h.function,
            Header::Generic(h) => h.function,
        }
    }

    /// Response required flag (W-bit).
    pub fn require_response(&self) -> bool {
        match self {
            Header::Hsms(h) => h.require_response,
            Header::SecsI(h) => h.require_response,
            Header::Generic(h) => h.require_response,
        }
    }

    /// Encode the header to bytes.
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Header::Hsms(h) => h.encode().to_vec(),
            Header::SecsI(h) => h.encode().to_vec(),
            Header::Generic(_) => Vec::new(),
        }
    }

    /// Get the HSMS header, if this is one.
    pub fn as_hsms(&self) -> Option<&HsmsHeader> {
        match self {
            Header::Hsms(h) => Some(h),
            _ => None,
        }
    }

    /// Get the SECS-I header, if this is one.
    pub fn as_secsi(&self) -> Option<&SecsIHeader> {
        match self {
            Header::SecsI(h) => Some(h),
            _ => None,
        }
    }
}

impl fmt::Display for Header {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Header::Hsms(h) => h.fmt(f),
            Header::SecsI(h) => h.fmt(f),
            Header::Generic(h) => write!(
                f,
                "{{device_id:0x{:04x}, stream:{:02}, function:{:02}, system:0x{:08x}, require_response:{}}}",
                h.device_id,
                h.stream,
                h.function,
                h.system,
                if h.require_response { "True" } else { "False" }
            ),
        }
    }
}

/// Complete message with header and data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// message header
    pub header: Header,
    /// message data (encoded SECS-II data)
    pub data: Vec<u8>,
}

impl Message {
    /// Create a message.
    pub fn new(header: Header, data: Vec<u8>) -> Self {
        Self { header, data }
    }
}

impl fmt::Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "'header': {} ", self.header)
    }
}
