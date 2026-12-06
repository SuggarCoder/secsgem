//! HSMS message header.

use std::fmt;

use crate::{Error, Result};

/// HSMS session type (SType).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum HsmsSType {
    /// Data message (stream/function)
    DataMessage = 0,
    /// Select request
    SelectReq = 1,
    /// Select response
    SelectRsp = 2,
    /// Deselect request
    DeselectReq = 3,
    /// Deselect response
    DeselectRsp = 4,
    /// Linktest request
    LinktestReq = 5,
    /// Linktest response
    LinktestRsp = 6,
    /// Reject request
    RejectReq = 7,
    /// Separate request
    SeparateReq = 9,
}

impl HsmsSType {
    /// Numeric value of the session type.
    pub fn value(self) -> u8 {
        self as u8
    }

    /// Get the session type for a numeric value.
    pub fn from_value(value: u8) -> Option<Self> {
        Some(match value {
            0 => HsmsSType::DataMessage,
            1 => HsmsSType::SelectReq,
            2 => HsmsSType::SelectRsp,
            3 => HsmsSType::DeselectReq,
            4 => HsmsSType::DeselectRsp,
            5 => HsmsSType::LinktestReq,
            6 => HsmsSType::LinktestRsp,
            7 => HsmsSType::RejectReq,
            9 => HsmsSType::SeparateReq,
            _ => return None,
        })
    }

    /// Text representation of the session type.
    pub fn text(self) -> &'static str {
        match self {
            HsmsSType::DataMessage => "Data.msg",
            HsmsSType::SelectReq => "Select.req",
            HsmsSType::SelectRsp => "Select.rsp",
            HsmsSType::DeselectReq => "Deselect.req",
            HsmsSType::DeselectRsp => "Deselect.rsp",
            HsmsSType::LinktestReq => "Linktest.req",
            HsmsSType::LinktestRsp => "Linktest.rsp",
            HsmsSType::RejectReq => "Reject.req",
            HsmsSType::SeparateReq => "Separate.req",
        }
    }
}

/// HSMS message header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HsmsHeader {
    /// system bytes (message id)
    pub system: u32,
    /// session/device id
    pub device_id: u16,
    /// stream (byte 2 without W-bit)
    pub stream: u8,
    /// function (byte 3)
    pub function: u8,
    /// W-bit
    pub require_response: bool,
    /// presentation type
    pub p_type: u8,
    /// session type
    pub s_type: HsmsSType,
}

impl HsmsHeader {
    /// Length of an encoded header.
    pub const LENGTH: usize = 10;

    /// Create a header with all fields.
    pub fn new(
        system: u32,
        device_id: u16,
        stream: u8,
        function: u8,
        require_response: bool,
        p_type: u8,
        s_type: HsmsSType,
    ) -> Self {
        Self {
            system,
            device_id,
            stream,
            function,
            require_response,
            p_type,
            s_type,
        }
    }

    fn control(system: u32, s_type: HsmsSType) -> Self {
        Self::new(system, 0xFFFF, 0, 0, false, 0, s_type)
    }

    /// Header for a data message (stream/function).
    pub fn stream_function(
        system: u32,
        stream: u8,
        function: u8,
        require_response: bool,
        device_id: u16,
    ) -> Self {
        Self::new(
            system,
            device_id,
            stream,
            function,
            require_response,
            0,
            HsmsSType::DataMessage,
        )
    }

    /// Header for a select request.
    pub fn select_req(system: u32) -> Self {
        Self::control(system, HsmsSType::SelectReq)
    }

    /// Header for a select response.
    pub fn select_rsp(system: u32) -> Self {
        Self::control(system, HsmsSType::SelectRsp)
    }

    /// Header for a deselect request.
    pub fn deselect_req(system: u32) -> Self {
        Self::control(system, HsmsSType::DeselectReq)
    }

    /// Header for a deselect response.
    pub fn deselect_rsp(system: u32) -> Self {
        Self::control(system, HsmsSType::DeselectRsp)
    }

    /// Header for a linktest request.
    pub fn linktest_req(system: u32) -> Self {
        Self::control(system, HsmsSType::LinktestReq)
    }

    /// Header for a linktest response.
    pub fn linktest_rsp(system: u32) -> Self {
        Self::control(system, HsmsSType::LinktestRsp)
    }

    /// Header for a reject request.
    pub fn reject_req(system: u32, s_type: HsmsSType, reason: u8) -> Self {
        Self::new(
            system,
            0xFFFF,
            s_type.value(),
            reason,
            false,
            0,
            HsmsSType::RejectReq,
        )
    }

    /// Header for a separate request.
    pub fn separate_req(system: u32) -> Self {
        Self::control(system, HsmsSType::SeparateReq)
    }

    /// Encode the header.
    ///
    /// ```
    /// use secsgem::hsms::HsmsHeader;
    /// let header = HsmsHeader::linktest_req(2);
    /// assert_eq!(secsgem::common::format_hex(&header.encode()), "ff:ff:00:00:00:05:00:00:00:02");
    /// ```
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let mut result = [0u8; Self::LENGTH];
        result[0..2].copy_from_slice(&self.device_id.to_be_bytes());
        result[2] = if self.require_response {
            self.stream | 0b1000_0000
        } else {
            self.stream
        };
        result[3] = self.function;
        result[4] = self.p_type;
        result[5] = self.s_type.value();
        result[6..10].copy_from_slice(&self.system.to_be_bytes());
        result
    }

    /// Decode a header.
    pub fn decode(data: &[u8]) -> Result<Self> {
        if data.len() != Self::LENGTH {
            return Err(Error::value(format!(
                "HSMS header requires {} bytes, got {}",
                Self::LENGTH,
                data.len()
            )));
        }

        let s_type = HsmsSType::from_value(data[5])
            .ok_or_else(|| Error::value(format!("{} is not a valid HsmsSType", data[5])))?;

        Ok(Self {
            device_id: u16::from_be_bytes([data[0], data[1]]),
            stream: data[2] & 0b0111_1111,
            require_response: data[2] & 0b1000_0000 != 0,
            function: data[3],
            p_type: data[4],
            s_type,
            system: u32::from_be_bytes([data[6], data[7], data[8], data[9]]),
        })
    }
}

impl fmt::Display for HsmsHeader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{{device_id:0x{:04x}, stream:{:02}, function:{:02}, p_type:0x{:02x}, s_type:0x{:02x}, system:0x{:08x}, require_response:{}}}",
            self.device_id,
            self.stream,
            self.function,
            self.p_type,
            self.s_type.value(),
            self.system,
            if self.require_response { "True" } else { "False" }
        )
    }
}
