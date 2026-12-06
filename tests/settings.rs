//! Port of test_secsi_settings.py and test_secsitcp_settings.py.

use std::sync::Arc;

use secsgem::common::{DeviceType, Settings};
use secsgem::secs::StreamsFunctions;
use secsgem::secsitcp::{SecsITcpConnectMode, SecsITcpSettings};

// ---------------------------------------------------------------------------------------------
// test_secsi_settings.py
// ---------------------------------------------------------------------------------------------

#[cfg(feature = "serial")]
mod secsi {
    use super::*;
    use secsgem::secsi::SecsISettings;

    #[test]
    fn secsi_without_args() {
        let settings = SecsISettings::new();

        assert_eq!(settings.device_type(), DeviceType::Host);
        assert!(settings.streams_functions().function(1, 1).is_some());
        assert_eq!(settings.device_id(), 0);
        assert_eq!(settings.common().establish_communication_timeout(), 10.0);

        assert_eq!(settings.port(), "");
        assert_eq!(settings.speed(), 9600);
    }

    #[test]
    fn secsi_with_args() {
        let settings = SecsISettings::new()
            .with_device_type(DeviceType::Host)
            .with_device_id(1)
            .with_establish_communication_timeout(1.0)
            .with_port("SomePort")
            .with_speed(1234);

        assert_eq!(settings.device_type(), DeviceType::Host);
        let _: &Arc<StreamsFunctions> = settings.streams_functions();
        assert_eq!(settings.device_id(), 1);
        assert_eq!(settings.common().establish_communication_timeout(), 1.0);

        assert_eq!(settings.port(), "SomePort");
        assert_eq!(settings.speed(), 1234);
    }
}

// ---------------------------------------------------------------------------------------------
// test_secsitcp_settings.py
// ---------------------------------------------------------------------------------------------

#[test]
fn secsitcp_without_args() {
    let settings = SecsITcpSettings::new();

    assert_eq!(settings.device_type(), DeviceType::Host);
    assert!(settings.streams_functions().function(1, 1).is_some());
    assert_eq!(settings.device_id(), 0);
    assert_eq!(settings.common().establish_communication_timeout(), 10.0);

    assert_eq!(settings.connect_mode(), SecsITcpConnectMode::Client);
    assert_eq!(settings.address(), "127.0.0.1");
    assert_eq!(settings.port(), 5000);
}

#[test]
fn secsitcp_with_args() {
    let settings = SecsITcpSettings::new()
        .with_device_type(DeviceType::Host)
        .with_device_id(1)
        .with_establish_communication_timeout(1.0)
        .with_connect_mode(SecsITcpConnectMode::Server)
        .with_address("123.123.123.123")
        .with_port(1234);

    assert_eq!(settings.device_type(), DeviceType::Host);
    let _: &Arc<StreamsFunctions> = settings.streams_functions();
    assert_eq!(settings.device_id(), 1);
    assert_eq!(settings.common().establish_communication_timeout(), 1.0);

    assert_eq!(settings.connect_mode(), SecsITcpConnectMode::Server);
    assert_eq!(settings.address(), "123.123.123.123");
    assert_eq!(settings.port(), 1234);
}
