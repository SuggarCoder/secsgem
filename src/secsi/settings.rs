//! SECS-I (serial) settings.

use std::sync::Arc;

use super::SecsIProtocol;
use crate::common::settings::impl_common_settings_builder;
use crate::common::{CommonSettings, Connection, Protocol, SerialConnection, Settings};

/// Settings for a SECS-I connection over a serial port.
///
/// ```
/// use secsgem::secsi::SecsISettings;
///
/// let settings = SecsISettings::new().with_port("COM1");
/// assert_eq!(settings.port(), "COM1");
/// assert_eq!(settings.speed(), 9600);
/// ```
#[derive(Clone, Debug)]
pub struct SecsISettings {
    common: CommonSettings,
    port: String,
    speed: u32,
}

impl Default for SecsISettings {
    fn default() -> Self {
        Self {
            common: CommonSettings::default(),
            port: String::new(),
            speed: 9600,
        }
    }
}

impl_common_settings_builder!(SecsISettings);

impl SecsISettings {
    /// Create settings with default values.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the serial port (default: "").
    pub fn with_port(mut self, value: impl Into<String>) -> Self {
        self.port = value.into();
        self
    }

    /// Set the baud rate (default: 9600).
    pub fn with_speed(mut self, value: u32) -> Self {
        self.speed = value;
        self
    }

    /// Serial port.
    pub fn port(&self) -> &str {
        &self.port
    }

    /// Baud rate.
    pub fn speed(&self) -> u32 {
        self.speed
    }
}

impl Settings for SecsISettings {
    fn common(&self) -> &CommonSettings {
        &self.common
    }

    fn name(&self) -> String {
        format!("SECSI-{}", self.port)
    }

    fn generate_thread_name(&self, functionality: &str) -> String {
        format!("secsgem_SecsI_{functionality}_{}@{}", self.port, self.speed)
    }

    fn create_connection(&self) -> Arc<dyn Connection> {
        Arc::new(SerialConnection::new(self.port.clone(), self.speed))
    }

    fn create_protocol(self: Arc<Self>) -> Arc<dyn Protocol> {
        SecsIProtocol::new(self)
    }

    fn serialize_data(&self) -> Vec<(&'static str, String)> {
        vec![
            ("port", self.port.clone()),
            ("baud_rate", self.speed.to_string()),
            ("device_id", self.common.device_id().to_string()),
            ("name", self.name()),
        ]
    }
}
