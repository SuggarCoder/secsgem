//! Port of test_hsms_packets.py, test_hsms_connection_state_machine.py and test_hsms_settings.py.

use std::sync::Arc;

use secsgem::common::{DeviceType, Settings};
use secsgem::hsms::{
    ConnectionState, ConnectionStateMachine, HsmsBlock, HsmsConnectMode, HsmsHeader, HsmsMessage,
    HsmsSType, HsmsSettings,
};
use secsgem::Error;

// ---------------------------------------------------------------------------------------------
// test_hsms_packets.py
// ---------------------------------------------------------------------------------------------

fn check_encode(header: HsmsHeader, expected: &[u8]) {
    assert_eq!(header.encode().as_slice(), expected);
}

fn check_encode_packet(header: HsmsHeader, expected: &[u8]) {
    let packet = HsmsMessage::new(header, Vec::new());
    assert_eq!(packet.blocks()[0].encode(), expected);
}

#[allow(clippy::too_many_arguments)]
fn check_decode(
    data: &[u8],
    function: u8,
    stream: u8,
    s_type: u8,
    require_response: bool,
    system: u32,
    device_id: u16,
) {
    let block = HsmsBlock::decode(data).unwrap();
    let packet = HsmsMessage::from_block(block);

    assert_eq!(packet.header.function, function);
    assert_eq!(packet.header.stream, stream);
    assert_eq!(packet.header.p_type, 0);
    assert_eq!(packet.header.s_type.value(), s_type);
    assert_eq!(packet.header.require_response, require_response);
    assert_eq!(packet.header.system, system);
    assert_eq!(packet.header.device_id, device_id);
}

#[test]
fn select_req_header_encode() {
    check_encode(
        HsmsHeader::select_req(123),
        b"\xff\xff\x00\x00\x00\x01\x00\x00\x00{",
    );
}

#[test]
fn select_req_header_encode_packet() {
    check_encode_packet(
        HsmsHeader::select_req(123),
        b"\x00\x00\x00\n\xff\xff\x00\x00\x00\x01\x00\x00\x00{",
    );
}

#[test]
fn select_req_header_decode() {
    check_decode(
        b"\x00\x00\x00\n\xff\xff\x00\x00\x00\x01\x00\x00\x00{",
        0,
        0,
        1,
        false,
        123,
        0xFFFF,
    );
}

#[test]
fn select_rsp_header_encode() {
    check_encode(
        HsmsHeader::select_rsp(123),
        b"\xff\xff\x00\x00\x00\x02\x00\x00\x00{",
    );
}

#[test]
fn select_rsp_header_encode_packet() {
    check_encode_packet(
        HsmsHeader::select_rsp(123),
        b"\x00\x00\x00\n\xff\xff\x00\x00\x00\x02\x00\x00\x00{",
    );
}

#[test]
fn select_rsp_header_decode() {
    check_decode(
        b"\x00\x00\x00\n\xff\xff\x00\x00\x00\x02\x00\x00\x00{",
        0,
        0,
        2,
        false,
        123,
        0xFFFF,
    );
}

#[test]
fn deselect_req_header_encode() {
    check_encode(
        HsmsHeader::deselect_req(123),
        b"\xff\xff\x00\x00\x00\x03\x00\x00\x00{",
    );
}

#[test]
fn deselect_req_header_encode_packet() {
    check_encode_packet(
        HsmsHeader::deselect_req(123),
        b"\x00\x00\x00\n\xff\xff\x00\x00\x00\x03\x00\x00\x00{",
    );
}

#[test]
fn deselect_req_header_decode() {
    check_decode(
        b"\x00\x00\x00\n\xff\xff\x00\x00\x00\x03\x00\x00\x00{",
        0,
        0,
        3,
        false,
        123,
        0xFFFF,
    );
}

#[test]
fn deselect_rsp_header_encode() {
    check_encode(
        HsmsHeader::deselect_rsp(123),
        b"\xff\xff\x00\x00\x00\x04\x00\x00\x00{",
    );
}

#[test]
fn deselect_rsp_header_encode_packet() {
    check_encode_packet(
        HsmsHeader::deselect_rsp(123),
        b"\x00\x00\x00\n\xff\xff\x00\x00\x00\x04\x00\x00\x00{",
    );
}

#[test]
fn deselect_rsp_header_decode() {
    check_decode(
        b"\x00\x00\x00\n\xff\xff\x00\x00\x00\x04\x00\x00\x00{",
        0,
        0,
        4,
        false,
        123,
        0xFFFF,
    );
}

#[test]
fn linktest_req_header_encode() {
    check_encode(
        HsmsHeader::linktest_req(123),
        b"\xff\xff\x00\x00\x00\x05\x00\x00\x00{",
    );
}

#[test]
fn linktest_req_header_encode_packet() {
    check_encode_packet(
        HsmsHeader::linktest_req(123),
        b"\x00\x00\x00\n\xff\xff\x00\x00\x00\x05\x00\x00\x00{",
    );
}

#[test]
fn linktest_req_header_decode() {
    check_decode(
        b"\x00\x00\x00\n\xff\xff\x00\x00\x00\x05\x00\x00\x00{",
        0,
        0,
        5,
        false,
        123,
        0xFFFF,
    );
}

#[test]
fn linktest_rsp_header_encode() {
    check_encode(
        HsmsHeader::linktest_rsp(123),
        b"\xff\xff\x00\x00\x00\x06\x00\x00\x00{",
    );
}

#[test]
fn linktest_rsp_header_encode_packet() {
    check_encode_packet(
        HsmsHeader::linktest_rsp(123),
        b"\x00\x00\x00\n\xff\xff\x00\x00\x00\x06\x00\x00\x00{",
    );
}

#[test]
fn linktest_rsp_header_decode() {
    check_decode(
        b"\x00\x00\x00\n\xff\xff\x00\x00\x00\x06\x00\x00\x00{",
        0,
        0,
        6,
        false,
        123,
        0xFFFF,
    );
}

#[test]
fn reject_req_header_encode() {
    check_encode(
        HsmsHeader::reject_req(123, HsmsSType::SelectReq, 1),
        b"\xff\xff\x01\x01\x00\x07\x00\x00\x00{",
    );
}

#[test]
fn reject_req_header_encode_packet() {
    check_encode_packet(
        HsmsHeader::reject_req(123, HsmsSType::SelectReq, 1),
        b"\x00\x00\x00\n\xff\xff\x01\x01\x00\x07\x00\x00\x00{",
    );
}

#[test]
fn reject_req_header_decode() {
    check_decode(
        b"\x00\x00\x00\n\xff\xff\x01\x01\x00\x07\x00\x00\x00{",
        1,
        1,
        7,
        false,
        123,
        0xFFFF,
    );
}

#[test]
fn separate_req_header_encode() {
    check_encode(
        HsmsHeader::separate_req(123),
        b"\xff\xff\x00\x00\x00\t\x00\x00\x00{",
    );
}

#[test]
fn separate_req_header_encode_packet() {
    check_encode_packet(
        HsmsHeader::separate_req(123),
        b"\x00\x00\x00\n\xff\xff\x00\x00\x00\t\x00\x00\x00{",
    );
}

#[test]
fn separate_req_header_decode() {
    check_decode(
        b"\x00\x00\x00\n\xff\xff\x00\x00\x00\t\x00\x00\x00{",
        0,
        0,
        9,
        false,
        123,
        0xFFFF,
    );
}

#[test]
fn stream_function_header_encode() {
    check_encode(
        HsmsHeader::stream_function(123, 1, 1, true, 100),
        b"\x00d\x81\x01\x00\x00\x00\x00\x00{",
    );
}

#[test]
fn stream_function_header_encode_packet() {
    check_encode_packet(
        HsmsHeader::stream_function(123, 1, 1, true, 100),
        b"\x00\x00\x00\n\x00d\x81\x01\x00\x00\x00\x00\x00{",
    );
}

#[test]
fn stream_function_header_decode() {
    check_decode(
        b"\x00\x00\x00\n\x00d\x81\x01\x00\x00\x00\x00\x00{",
        1,
        1,
        0,
        true,
        123,
        100,
    );
}

#[test]
fn packet_repr() {
    let block = HsmsBlock::decode(b"\x00\x00\x00\n\x00d\x81\x01\x00\x00\x00\x00\x00{").unwrap();
    let packet = HsmsMessage::from_block(block);

    // Python's repr maps to Debug in Rust; check it contains the relevant content.
    let repr = format!("{packet:?}");
    assert!(repr.starts_with("HsmsMessage"), "{repr}");
    assert!(repr.contains("device_id: 100"), "{repr}");
    assert!(repr.contains("system: 123"), "{repr}");
    assert!(repr.contains("require_response: true"), "{repr}");
    assert!(repr.contains("data: []"), "{repr}");

    // the header Display matches the Python HsmsHeader repr content
    assert_eq!(
        format!("HsmsHeader({})", packet.header),
        "HsmsHeader({device_id:0x0064, stream:01, function:01, p_type:0x00, s_type:0x00, system:0x0000007b, require_response:True})"
    );
}

#[test]
fn packet_str() {
    let block = HsmsBlock::decode(b"\x00\x00\x00\n\x00d\x81\x01\x00\x00\x00\x00\x00{").unwrap();
    let packet = HsmsMessage::from_block(block);

    assert_eq!(
        packet.to_string(),
        "'header': {device_id:0x0064, stream:01, function:01, p_type:0x00, s_type:0x00, system:0x0000007b, require_response:True} "
    );
}

// ---------------------------------------------------------------------------------------------
// test_hsms_connection_state_machine.py
// ---------------------------------------------------------------------------------------------

#[test]
fn initial_state() {
    let csm = ConnectionStateMachine::new();

    assert_eq!(csm.current(), ConnectionState::NotConnected);
}

#[test]
fn invalid_transition_name() {
    let csm = ConnectionStateMachine::new();

    let err = csm.perform_transition("invalid").unwrap_err();
    assert!(matches!(err, Error::UnknownTransition(_)));
    assert_eq!(err.to_string(), "Invalid transition: invalid");
}

/// Create a state machine in the requested source state.
///
/// Python sets the internal current state directly; the Rust state machine has no setter,
/// so the source state is reached via valid transitions.
fn machine_in(source: ConnectionState) -> ConnectionStateMachine {
    let csm = ConnectionStateMachine::new();
    match source {
        ConnectionState::NotConnected => {}
        ConnectionState::ConnectedNotSelected => csm.connect().unwrap(),
        ConnectionState::ConnectedSelected => {
            csm.connect().unwrap();
            csm.select().unwrap();
        }
        ConnectionState::Connected => unreachable!("parent state can't be current"),
    }
    assert_eq!(csm.current(), source);
    csm
}

fn perform(csm: &ConnectionStateMachine, transition: &str) -> secsgem::Result<()> {
    match transition {
        "connect" => csm.connect(),
        "disconnect" => csm.disconnect(),
        "select" => csm.select(),
        "deselect" => csm.deselect(),
        other => panic!("unknown transition {other}"),
    }
}

#[test]
fn state_transitions() {
    use ConnectionState::*;

    let cases: Vec<(&str, ConnectionState, Option<ConnectionState>, &str)> = vec![
        ("connect", NotConnected, Some(ConnectedNotSelected), ""),
        (
            "connect",
            ConnectedNotSelected,
            None,
            "Invalid source state for transition 'connect': CONNECTED_NOT_SELECTED (expected NOT_CONNECTED)",
        ),
        (
            "connect",
            ConnectedSelected,
            None,
            "Invalid source state for transition 'connect': CONNECTED_SELECTED (expected NOT_CONNECTED)",
        ),
        (
            "disconnect",
            NotConnected,
            None,
            "Invalid source state for transition 'disconnect': NOT_CONNECTED (expected CONNECTED_NOT_SELECTED/CONNECTED_SELECTED)",
        ),
        ("disconnect", ConnectedNotSelected, Some(NotConnected), ""),
        ("disconnect", ConnectedSelected, Some(NotConnected), ""),
        (
            "select",
            NotConnected,
            None,
            "Invalid source state for transition 'select': NOT_CONNECTED (expected CONNECTED_NOT_SELECTED)",
        ),
        ("select", ConnectedNotSelected, Some(ConnectedSelected), ""),
        (
            "select",
            ConnectedSelected,
            None,
            "Invalid source state for transition 'select': CONNECTED_SELECTED (expected CONNECTED_NOT_SELECTED)",
        ),
        (
            "deselect",
            NotConnected,
            None,
            "Invalid source state for transition 'deselect': NOT_CONNECTED (expected CONNECTED_SELECTED)",
        ),
        (
            "deselect",
            ConnectedNotSelected,
            None,
            "Invalid source state for transition 'deselect': CONNECTED_NOT_SELECTED (expected CONNECTED_SELECTED)",
        ),
        ("deselect", ConnectedSelected, Some(ConnectedNotSelected), ""),
    ];

    for (transition, source, expected_destination, exception_text) in cases {
        let csm = machine_in(source);

        match expected_destination {
            None => {
                let err = perform(&csm, transition).unwrap_err();
                assert!(
                    matches!(err, Error::WrongSourceState { .. }),
                    "{transition} from {source:?}"
                );
                assert_eq!(err.to_string(), exception_text);
                assert_eq!(csm.current(), source);
            }
            Some(destination) => {
                perform(&csm, transition).unwrap();

                assert_eq!(csm.current(), destination, "{transition} from {source:?}");
                assert!(csm.is_active(destination));
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// test_hsms_settings.py
// ---------------------------------------------------------------------------------------------

#[test]
fn settings_without_args() {
    let settings = HsmsSettings::new();

    assert_eq!(settings.device_type(), DeviceType::Host);
    assert!(settings.streams_functions().function(1, 1).is_some());
    assert_eq!(settings.device_id(), 0);
    assert_eq!(settings.common().establish_communication_timeout(), 10.0);

    assert_eq!(settings.connect_mode(), HsmsConnectMode::Active);
    assert_eq!(settings.address(), "127.0.0.1");
    assert_eq!(settings.port(), 5000);
}

#[test]
fn settings_with_args() {
    let settings = HsmsSettings::new()
        .with_device_type(DeviceType::Host)
        .with_device_id(1)
        .with_establish_communication_timeout(1.0)
        .with_connect_mode(HsmsConnectMode::Passive)
        .with_address("123.123.123.123")
        .with_port(1234);

    assert_eq!(settings.device_type(), DeviceType::Host);
    let _: &Arc<secsgem::secs::StreamsFunctions> = settings.streams_functions();
    assert_eq!(settings.device_id(), 1);
    assert_eq!(settings.common().establish_communication_timeout(), 1.0);

    assert_eq!(settings.connect_mode(), HsmsConnectMode::Passive);
    assert_eq!(settings.address(), "123.123.123.123");
    assert_eq!(settings.port(), 1234);
}
