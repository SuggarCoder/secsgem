//! HSMS settings.

use std::fmt;
use std::sync::Arc;

use super::HsmsProtocol;
use crate::common::settings::impl_common_settings_builder;
use crate::common::{
    CommonSettings, Connection, Protocol, Settings, TcpConnection, TcpEndpoint, TcpMode,
};

/// HSMS connect mode (active or passive).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum HsmsConnectMode {
    /// Connect to the remote (TCP client).
    #[default]
    Active,
    /// Wait for the remote to connect (TCP server).
    Passive,
}

impl fmt::Display for HsmsConnectMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            HsmsConnectMode::Active => "Active",
            HsmsConnectMode::Passive => "Passive",
        })
    }
}

/// Factory creating a custom connection, e.g. for tests.
pub type ConnectionFactory = Arc<dyn Fn() -> Arc<dyn Connection> + Send + Sync>;

/// Settings for an HSMS connection.
///
/// ```
/// use secsgem::common::{DeviceType, Settings};
/// use secsgem::hsms::HsmsSettings;
///
/// let settings = HsmsSettings::new().with_device_type(DeviceType::Equipment);
/// assert_eq!(settings.device_type().to_string(), "Equipment");
/// assert_eq!(settings.address(), "127.0.0.1");
/// assert_eq!(settings.port(), 5000);
/// ```
#[derive(Clone)]
pub struct HsmsSettings {
    common: CommonSettings,
    connect_mode: HsmsConnectMode,
    address: String,
    port: u16,
    connection_factory: Option<ConnectionFactory>,
}

impl Default for HsmsSettings {
    fn default() -> Self {
        Self {
            common: CommonSettings::default(),
            connect_mode: HsmsConnectMode::Active,
            address: "127.0.0.1".to_string(),
            port: 5000,
            connection_factory: None,
        }
    }
}

impl fmt::Debug for HsmsSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HsmsSettings")
            .field("common", &self.common)
            .field("connect_mode", &self.connect_mode)
            .field("address", &self.address)
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

impl_common_settings_builder!(HsmsSettings);

impl HsmsSettings {
    /// Create settings with default values.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the connect mode (default: active).
    pub fn with_connect_mode(mut self, value: HsmsConnectMode) -> Self {
        self.connect_mode = value;
        self
    }

    /// Set the remote (active) or local (passive) address (default: "127.0.0.1").
    pub fn with_address(mut self, value: impl Into<String>) -> Self {
        self.address = value.into();
        self
    }

    /// Set the TCP port (default: 5000).
    pub fn with_port(mut self, value: u16) -> Self {
        self.port = value;
        self
    }

    /// Use a custom connection instead of the TCP connection.
    pub fn with_connection_factory(
        mut self,
        factory: impl Fn() -> Arc<dyn Connection> + Send + Sync + 'static,
    ) -> Self {
        self.connection_factory = Some(Arc::new(factory));
        self
    }

    /// Get the connect mode.
    pub fn connect_mode(&self) -> HsmsConnectMode {
        self.connect_mode
    }

    /// Get the address.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// Get the port.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Check if the connection is active.
    pub fn is_active(&self) -> bool {
        self.connect_mode == HsmsConnectMode::Active
    }

    /// Create the HSMS protocol for these settings.
    pub fn create_hsms_protocol(self: Arc<Self>) -> Arc<HsmsProtocol> {
        HsmsProtocol::new(self)
    }
}

impl Settings for HsmsSettings {
    fn common(&self) -> &CommonSettings {
        &self.common
    }

    fn name(&self) -> String {
        format!("HSMS-{}_{}:{}", self.connect_mode, self.address, self.port)
    }

    fn generate_thread_name(&self, functionality: &str) -> String {
        format!(
            "secsgem_HSMS_{functionality}_{}_{}:{}",
            self.connect_mode, self.address, self.port
        )
    }

    fn create_connection(&self) -> Arc<dyn Connection> {
        if let Some(factory) = &self.connection_factory {
            return factory();
        }

        let mode = match self.connect_mode {
            HsmsConnectMode::Active => TcpMode::Client,
            HsmsConnectMode::Passive => TcpMode::Server,
        };
        Arc::new(TcpConnection::new(
            mode,
            TcpEndpoint::new(
                self.address.clone(),
                self.port,
                self.common.timeouts().t5,
                format!("HSMS {}", self.connect_mode),
            ),
        ))
    }

    fn create_protocol(self: Arc<Self>) -> Arc<dyn Protocol> {
        HsmsProtocol::new(self)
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
