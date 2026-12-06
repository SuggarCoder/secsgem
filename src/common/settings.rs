//! Settings shared by all protocols.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use super::{Connection, Protocol, Timeouts};
use crate::secs::data_items::DataItems;
use crate::secs::StreamsFunctions;

/// Type of device (equipment or host).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum DeviceType {
    /// This device is equipment
    Equipment,
    /// This device is host
    #[default]
    Host,
}

impl fmt::Display for DeviceType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            DeviceType::Equipment => "Equipment",
            DeviceType::Host => "Host",
        })
    }
}

/// Settings common to all protocols.
#[derive(Debug)]
pub struct CommonSettings {
    timeouts: Timeouts,
    device_type: DeviceType,
    streams_functions: Arc<StreamsFunctions>,
    device_id: u16,
    establish_communication_timeout: AtomicU64,
}

impl Default for CommonSettings {
    fn default() -> Self {
        Self {
            timeouts: Timeouts::default(),
            device_type: DeviceType::Host,
            streams_functions: Arc::new(StreamsFunctions::new()),
            device_id: 0,
            establish_communication_timeout: AtomicU64::new(10f64.to_bits()),
        }
    }
}

impl Clone for CommonSettings {
    fn clone(&self) -> Self {
        Self {
            timeouts: self.timeouts,
            device_type: self.device_type,
            streams_functions: self.streams_functions.clone(),
            device_id: self.device_id,
            establish_communication_timeout: AtomicU64::new(
                self.establish_communication_timeout.load(Ordering::SeqCst),
            ),
        }
    }
}

impl CommonSettings {
    /// Communication timeouts.
    pub fn timeouts(&self) -> &Timeouts {
        &self.timeouts
    }

    /// Device type (default: host).
    pub fn device_type(&self) -> DeviceType {
        self.device_type
    }

    /// Container with streams/functions.
    pub fn streams_functions(&self) -> &Arc<StreamsFunctions> {
        &self.streams_functions
    }

    /// Container with data items.
    pub fn data_items(&self) -> &DataItems {
        self.streams_functions.data_items()
    }

    /// Device id to use for the connection (default: 0).
    pub fn device_id(&self) -> u16 {
        self.device_id
    }

    /// Time in seconds to wait between CA requests (default: 10).
    pub fn establish_communication_timeout(&self) -> f64 {
        f64::from_bits(self.establish_communication_timeout.load(Ordering::SeqCst))
    }

    /// Change the time to wait between CA requests.
    pub fn set_establish_communication_timeout(&self, value: f64) {
        self.establish_communication_timeout
            .store(value.to_bits(), Ordering::SeqCst);
    }

    /// Change the communication timeouts.
    pub fn set_timeouts(&mut self, value: Timeouts) {
        self.timeouts = value;
    }

    /// Change the device type.
    pub fn set_device_type(&mut self, value: DeviceType) {
        self.device_type = value;
    }

    /// Change the streams/functions container.
    pub fn set_streams_functions(&mut self, value: Arc<StreamsFunctions>) {
        self.streams_functions = value;
    }

    /// Change the device id.
    pub fn set_device_id(&mut self, value: u16) {
        self.device_id = value;
    }
}

/// Settings of a protocol and its connection.
pub trait Settings: Send + Sync + fmt::Debug + 'static {
    /// Settings shared by all protocols.
    fn common(&self) -> &CommonSettings;

    /// Name of this configuration.
    fn name(&self) -> String;

    /// Generate a unique thread name for this configuration and a functionality.
    fn generate_thread_name(&self, functionality: &str) -> String;

    /// Create the connection for this configuration.
    fn create_connection(&self) -> Arc<dyn Connection>;

    /// Create the protocol for this configuration.
    fn create_protocol(self: Arc<Self>) -> Arc<dyn Protocol>;

    /// Data for serialization/debugging.
    fn serialize_data(&self) -> Vec<(&'static str, String)> {
        vec![
            ("name", self.name()),
            ("device_id", self.device_id().to_string()),
        ]
    }

    /// Communication timeouts.
    fn timeouts(&self) -> &Timeouts {
        self.common().timeouts()
    }

    /// Device type.
    fn device_type(&self) -> DeviceType {
        self.common().device_type()
    }

    /// Device id.
    fn device_id(&self) -> u16 {
        self.common().device_id()
    }

    /// Container with streams/functions.
    fn streams_functions(&self) -> &Arc<StreamsFunctions> {
        self.common().streams_functions()
    }

    /// Container with data items.
    fn data_items(&self) -> &DataItems {
        self.common().data_items()
    }
}

/// Implements the builder methods for the [`CommonSettings`] on a settings type with a `common` field.
macro_rules! impl_common_settings_builder {
    ($type:ty) => {
        impl $type {
            /// Set the communication timeouts.
            pub fn with_timeouts(mut self, value: $crate::common::Timeouts) -> Self {
                self.common.set_timeouts(value);
                self
            }

            /// Set the device type.
            pub fn with_device_type(mut self, value: $crate::common::DeviceType) -> Self {
                self.common.set_device_type(value);
                self
            }

            /// Set the streams/functions container.
            pub fn with_streams_functions(
                mut self,
                value: ::std::sync::Arc<$crate::secs::StreamsFunctions>,
            ) -> Self {
                self.common.set_streams_functions(value);
                self
            }

            /// Set the device id.
            pub fn with_device_id(mut self, value: u16) -> Self {
                self.common.set_device_id(value);
                self
            }

            /// Set the time in seconds to wait between CA requests.
            pub fn with_establish_communication_timeout(self, value: f64) -> Self {
                self.common.set_establish_communication_timeout(value);
                self
            }
        }
    };
}

pub(crate) use impl_common_settings_builder;
