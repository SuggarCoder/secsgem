//! SECS-I over TCP settings.

use std::fmt;
use std::sync::Arc;

use crate::common::settings::impl_common_settings_builder;
use crate::common::{
    CommonSettings, Connection, Protocol, Settings, TcpConnection, TcpEndpoint, TcpMode,
};
use crate::secsi::SecsIProtocol;

/// SECS-I over TCP connect mode (client or server).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum SecsITcpConnectMode {
    /// Connect to the remote.
    #[default]
    Client,
    /// Wait for the remote to connect.
    Server,
}

impl fmt::Display for SecsITcpConnectMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SecsITcpConnectMode::Client => "Client",
            SecsITcpConnectMode::Server => "Server",
        })
    }
}

/// Settings for a SECS-I over TCP connection.
///
/// ```
/// use secsgem::common::{DeviceType, Settings};
/// use secsgem::secsitcp::SecsITcpSettings;
///
/// let settings = SecsITcpSettings::new().with_device_type(DeviceType::Equipment);
/// assert_eq!(settings.device_type().to_string(), "Equipment");
/// assert_eq!(settings.address(), "127.0.0.1");
/// ```
#[derive(Clone, Debug)]
pub struct SecsITcpSettings {
    common: CommonSettings,
    connect_mode: SecsITcpConnectMode,
    address: String,
    port: u16,
}

impl Default for SecsITcpSettings {
    fn default() -> Self {
        Self {
            common: CommonSettings::default(),
            connect_mode: SecsITcpConnectMode::Client,
            address: "127.0.0.1".to_string(),
            port: 5000,
        }
    }
}

impl_common_settings_builder!(SecsITcpSettings);

impl SecsITcpSettings {
    /// Create settings with default values.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the connect mode (default: client).
    pub fn with_connect_mode(mut self, value: SecsITcpConnectMode) -> Self {
        self.connect_mode = value;
        self
    }

    /// Set the remote (client) or local (server) address (default: "127.0.0.1").
    pub fn with_address(mut self, value: impl Into<String>) -> Self {
        self.address = value.into();
        self
    }

    /// Set the TCP port (default: 5000).
    pub fn with_port(mut self, value: u16) -> Self {
        self.port = value;
        self
    }

    /// Connect mode.
    pub fn connect_mode(&self) -> SecsITcpConnectMode {
        self.connect_mode
    }

    /// Address.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// TCP port.
    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Settings for SecsITcpSettings {
    fn common(&self) -> &CommonSettings {
        &self.common
    }

    fn name(&self) -> String {
        format!(
            "SECSITCP-{}_{}:{}",
            self.connect_mode, self.address, self.port
        )
    }

    fn generate_thread_name(&self, functionality: &str) -> String {
        format!(
            "secsgem_SECSITCP_{functionality}_{}_{}:{}",
            self.connect_mode, self.address, self.port
        )
    }

    fn create_connection(&self) -> Arc<dyn Connection> {
        let mode = match self.connect_mode {
            SecsITcpConnectMode::Client => TcpMode::Client,
            SecsITcpConnectMode::Server => TcpMode::Server,
        };
        Arc::new(TcpConnection::new(
            mode,
            TcpEndpoint::new(
                self.address.clone(),
                self.port,
                self.common.timeouts().t5,
                format!("SECS-I/TCP {}", self.connect_mode),
            ),
        ))
    }

    fn create_protocol(self: Arc<Self>) -> Arc<dyn Protocol> {
        SecsIProtocol::new(self)
    }

    fn serialize_data(&self) -> Vec<(&'static str, String)> {
        vec![
            ("address", self.address.clone()),
            ("port", self.port.to_string()),
            ("connect_mode", self.connect_mode.to_string()),
            ("device_id", self.common.device_id().to_string()),
            ("name", self.name()),
        ]
    }
}
