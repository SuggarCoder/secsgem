//! Port of test_hsms_protocol.py.

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use common::MockHsmsConnection;
use secsgem::common::{Connection, Protocol, Timeouts};
use secsgem::hsms::{
    HsmsBlock, HsmsConnectMode, HsmsHeader, HsmsMessage, HsmsProtocol, HsmsSettings,
};
use secsgem::secs::StreamFunction;

/// Test fixture (Python setUp/tearDown).
struct Fixture {
    connection: Arc<MockHsmsConnection>,
    client: Arc<HsmsProtocol>,
}

impl Fixture {
    fn new(connect_mode: HsmsConnectMode) -> Self {
        Self::with_timeouts(connect_mode, Timeouts::default())
    }

    fn with_timeouts(connect_mode: HsmsConnectMode, timeouts: Timeouts) -> Self {
        Self::build(connect_mode, timeouts, None)
    }

    fn build(
        connect_mode: HsmsConnectMode,
        timeouts: Timeouts,
        linktest_timeout: Option<f64>,
    ) -> Self {
        let connection = MockHsmsConnection::new();
        let factory_connection = connection.clone();
        let settings = HsmsSettings::new()
            .with_connect_mode(connect_mode)
            .with_timeouts(timeouts)
            .with_connection_factory(move || factory_connection.clone() as Arc<dyn Connection>);

        let client = Arc::new(settings).create_hsms_protocol();
        if let Some(timeout) = linktest_timeout {
            client.set_linktest_timeout(timeout);
        }
        client.enable();

        Self { connection, client }
    }

    fn expect_block(&self, predicate: impl Fn(&HsmsBlock) -> bool) -> HsmsBlock {
        self.connection
            .expect_block(predicate)
            .expect("expected block not sent")
    }

    fn expect_s_type(&self, s_type: u8) -> HsmsBlock {
        self.expect_block(|b| b.header.s_type.value() == s_type)
    }

    fn expect_system(&self, system: u32) -> HsmsBlock {
        self.expect_block(|b| b.header.system == system)
    }

    fn simulate(&self, header: HsmsHeader) {
        self.connection
            .simulate_message(HsmsMessage::new(header, Vec::new()));
    }

    /// Simulate connect and (for active mode) wait for the automatic select request.
    fn connect_active_and_wait_select(&self) -> HsmsBlock {
        self.connection.simulate_connect();
        let packet = self.expect_s_type(0x01);
        assert_eq!(packet.header.device_id, 0xffff);
        packet
    }

    fn function(&self, stream: u8, function: u8) -> StreamFunction {
        self.client
            .settings()
            .streams_functions()
            .function(stream, function)
            .unwrap()
            .create()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.client.disable();
        // stop the protocol threads
        if self.connection.connected() {
            self.connection.simulate_disconnect();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// TestHsmsProtocolHandlerPassive
// ---------------------------------------------------------------------------------------------

#[test]
fn passive_system_counter_wrapping() {
    // The Rust protocol doesn't allow setting the counter, so check the counter increments with
    // wrapping arithmetic.
    let f = Fixture::new(HsmsConnectMode::Passive);

    let first = f.client.get_next_system_counter();
    let second = f.client.get_next_system_counter();
    assert_eq!(second, first.wrapping_add(1));
}

#[test]
fn passive_linktest_timer() {
    let f = Fixture::build(HsmsConnectMode::Passive, Timeouts::default(), Some(0.1));

    f.connection.simulate_connect();

    let packet = f.expect_s_type(0x05);
    assert_eq!(packet.header.s_type.value(), 0x05);
    assert_eq!(packet.header.device_id, 0xffff);

    f.simulate(HsmsHeader::linktest_rsp(packet.header.system));

    let packet = f.expect_s_type(0x05);
    assert_eq!(packet.header.s_type.value(), 0x05);
    assert_eq!(packet.header.device_id, 0xffff);
}

#[test]
fn passive_select() {
    let f = Fixture::new(HsmsConnectMode::Passive);
    f.connection.simulate_connect();

    let system_id = f.client.get_next_system_counter();
    f.simulate(HsmsHeader::select_req(system_id));

    let packet = f.expect_system(system_id);
    assert_eq!(packet.header.s_type.value(), 0x02);
    assert_eq!(packet.header.device_id, 0xffff);
}

#[test]
fn passive_select_while_disconnecting() {
    let f = Fixture::new(HsmsConnectMode::Passive);
    f.connection.simulate_connect();

    f.connection.set_disconnecting(true);

    let system_id = f.client.get_next_system_counter();
    f.simulate(HsmsHeader::select_req(system_id));

    let packet = f.expect_system(system_id);
    assert_eq!(packet.header.s_type.value(), 0x07);
    assert_eq!(packet.header.device_id, 0xffff);

    f.connection.set_disconnecting(false);
}

#[test]
fn passive_deselect() {
    let f = Fixture::new(HsmsConnectMode::Passive);
    f.connection.simulate_connect();

    let system_id = f.client.get_next_system_counter();
    f.simulate(HsmsHeader::select_req(system_id));

    let packet = f.expect_system(system_id);
    assert_eq!(packet.header.s_type.value(), 0x02);
    assert_eq!(packet.header.device_id, 0xffff);

    let system_id = f.client.get_next_system_counter();
    f.simulate(HsmsHeader::deselect_req(system_id));

    let packet = f.expect_system(system_id);
    assert_eq!(packet.header.s_type.value(), 0x04);
    assert_eq!(packet.header.device_id, 0xffff);
}

#[test]
fn passive_deselect_while_disconnecting() {
    let f = Fixture::new(HsmsConnectMode::Passive);
    f.connection.simulate_connect();

    let system_id = f.client.get_next_system_counter();
    f.simulate(HsmsHeader::select_req(system_id));

    let packet = f.expect_system(system_id);
    assert_eq!(packet.header.s_type.value(), 0x02);
    assert_eq!(packet.header.device_id, 0xffff);

    f.connection.set_disconnecting(true);

    let system_id = f.client.get_next_system_counter();
    f.simulate(HsmsHeader::deselect_req(system_id));

    let packet = f.expect_system(system_id);
    assert_eq!(packet.header.s_type.value(), 0x07);
    assert_eq!(packet.header.device_id, 0xffff);

    f.connection.set_disconnecting(false);
}

#[test]
fn passive_linktest() {
    let f = Fixture::new(HsmsConnectMode::Passive);
    f.connection.simulate_connect();

    f.connection.set_disconnecting(true);

    let system_id = f.client.get_next_system_counter();
    f.simulate(HsmsHeader::linktest_req(system_id));

    let packet = f.expect_system(system_id);
    assert_eq!(packet.header.s_type.value(), 0x07);
    assert_eq!(packet.header.device_id, 0xffff);

    f.connection.set_disconnecting(false);
}

#[test]
fn passive_linktest_while_disconnecting() {
    let f = Fixture::new(HsmsConnectMode::Passive);
    f.connection.simulate_connect();

    let system_id = f.client.get_next_system_counter();
    f.simulate(HsmsHeader::linktest_req(system_id));

    let packet = f.expect_system(system_id);
    assert_eq!(packet.header.s_type.value(), 0x06);
    assert_eq!(packet.header.device_id, 0xffff);
}

#[test]
fn passive_repr() {
    let f = Fixture::new(HsmsConnectMode::Passive);
    f.connection.simulate_connect();

    let text = f.client.to_string();
    assert!(text.starts_with("HsmsProtocol {"), "{text}");
    assert!(text.contains("'connect_mode': Passive"), "{text}");
    assert!(text.contains("'connected': True"), "{text}");
}

// ---------------------------------------------------------------------------------------------
// TestHsmsProtocolActive
// ---------------------------------------------------------------------------------------------

fn generate_stream_function_packet(
    system_id: u32,
    function: &StreamFunction,
    device_id: u16,
) -> HsmsMessage {
    HsmsMessage::new(
        HsmsHeader::stream_function(
            system_id,
            function.stream(),
            function.function(),
            true,
            device_id,
        ),
        function.encode().unwrap(),
    )
}

#[test]
fn active_select() {
    let f = Fixture::new(HsmsConnectMode::Active);

    let packet = f.connect_active_and_wait_select();
    assert_eq!(packet.header.s_type.value(), 0x01);

    f.simulate(HsmsHeader::select_rsp(packet.header.system));
}

#[test]
fn active_select_send_error() {
    let f = Fixture::new(HsmsConnectMode::Active);
    f.connection.fail_next_send();

    f.connection.simulate_connect();

    // the select request was not sent
    assert!(f
        .connection
        .blocks
        .expect(
            |b| b.header.s_type.value() == 0x01,
            Duration::from_millis(300)
        )
        .is_none());
}

#[test]
fn active_deselect() {
    let f = Fixture::new(HsmsConnectMode::Active);

    let packet = f.connect_active_and_wait_select();
    f.simulate(HsmsHeader::select_rsp(packet.header.system));

    let client = f.client.clone();
    let command_thread = std::thread::Builder::new()
        .name("TestHsmsProtocolActive_testDeselect".to_string())
        .spawn(move || client.send_deselect_req())
        .unwrap();

    let packet = f.expect_s_type(0x03);
    assert_eq!(packet.header.s_type.value(), 0x03);
    assert_eq!(packet.header.device_id, 0xffff);

    f.simulate(HsmsHeader::deselect_rsp(packet.header.system));

    let deadline = std::time::Instant::now() + Duration::from_secs(1);
    while !command_thread.is_finished() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(command_thread.is_finished());
    let response = command_thread.join().unwrap().expect("deselect response");
    assert_eq!(response.header.system(), packet.header.system);
}

#[test]
fn active_deselect_while_disconnecting() {
    let f = Fixture::new(HsmsConnectMode::Active);
    f.connection.simulate_connect();

    let system_id = f.client.get_next_system_counter();
    f.simulate(HsmsHeader::select_req(system_id));

    let packet = f.expect_system(system_id);
    assert_eq!(packet.header.s_type.value(), 0x02);
    assert_eq!(packet.header.device_id, 0xffff);

    f.connection.set_disconnecting(true);

    let system_id = f.client.get_next_system_counter();
    f.simulate(HsmsHeader::deselect_req(system_id));

    let packet = f.expect_system(system_id);
    assert_eq!(packet.header.s_type.value(), 0x07);
    assert_eq!(packet.header.device_id, 0xffff);

    f.connection.set_disconnecting(false);
}

#[test]
fn active_linktest() {
    let f = Fixture::new(HsmsConnectMode::Active);
    f.connection.simulate_connect();

    f.connection.set_disconnecting(true);

    let system_id = f.client.get_next_system_counter();
    f.simulate(HsmsHeader::linktest_req(system_id));

    let packet = f.expect_system(system_id);
    assert_eq!(packet.header.s_type.value(), 0x07);
    assert_eq!(packet.header.device_id, 0xffff);

    f.connection.set_disconnecting(false);
}

#[test]
fn active_linktest_while_disconnecting() {
    let f = Fixture::new(HsmsConnectMode::Active);
    f.connection.simulate_connect();

    let system_id = f.client.get_next_system_counter();
    f.simulate(HsmsHeader::linktest_req(system_id));

    let packet = f.expect_system(system_id);
    assert_eq!(packet.header.s_type.value(), 0x06);
    assert_eq!(packet.header.device_id, 0xffff);
}

#[test]
fn active_repr() {
    let f = Fixture::new(HsmsConnectMode::Active);
    f.connection.simulate_connect();

    let text = f.client.to_string();
    assert!(text.starts_with("HsmsProtocol {"), "{text}");
    assert!(text.contains("'connect_mode': Active"), "{text}");
}

#[test]
fn active_secs_packet_without_secs_decode() {
    let f = Fixture::new(HsmsConnectMode::Active);

    let received = Arc::new(AtomicUsize::new(0));
    let counter = received.clone();
    f.client.events().register("message_received", move |data| {
        let message = data.message().expect("message");
        assert_eq!(message.header.stream(), 1);
        assert_eq!(message.header.function(), 1);
        counter.fetch_add(1, Ordering::SeqCst);
    });

    let packet = f.connect_active_and_wait_select();
    f.simulate(HsmsHeader::select_rsp(packet.header.system));

    let system_id = f.client.get_next_system_counter();
    let s1f1 = f.function(1, 1);
    f.connection
        .simulate_message(generate_stream_function_packet(system_id, &s1f1, 0));

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while received.load(Ordering::SeqCst) == 0 && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(received.load(Ordering::SeqCst), 1);

    let _ = f.client.to_string();
}

#[test]
fn active_packet_sending_failed() {
    let f = Fixture::new(HsmsConnectMode::Active);
    // wait for the automatic select request, so it doesn't consume the send failure
    f.connect_active_and_wait_select();

    f.connection.fail_next_send();

    assert!(f
        .client
        .send_and_waitfor_response(&f.function(1, 1))
        .is_none());
}

#[test]
fn active_select_req_sending_failed() {
    let f = Fixture::new(HsmsConnectMode::Active);
    f.connect_active_and_wait_select();

    f.connection.fail_next_send();

    assert!(f.client.send_select_req().is_none());
}

#[test]
fn active_linktest_req_sending_failed() {
    let f = Fixture::new(HsmsConnectMode::Active);
    f.connect_active_and_wait_select();

    f.connection.fail_next_send();

    assert!(f.client.send_linktest_req().is_none());
}

#[test]
fn active_deselect_req_sending_failed() {
    let f = Fixture::new(HsmsConnectMode::Active);
    f.connect_active_and_wait_select();

    f.connection.fail_next_send();

    assert!(f.client.send_deselect_req().is_none());
}

#[test]
fn active_packet_sending_timeout() {
    let f = Fixture::with_timeouts(HsmsConnectMode::Active, Timeouts::default().t3(0.1));
    f.connection.simulate_connect();

    assert!(f
        .client
        .send_and_waitfor_response(&f.function(1, 1))
        .is_none());
}

#[test]
fn active_waiting_for_response_aborted_on_disconnect() {
    // T3 is long: without aborting the wait, the call would block for 45 s
    let f = Fixture::with_timeouts(HsmsConnectMode::Active, Timeouts::default().t3(45.0));
    let packet = f.connect_active_and_wait_select();
    f.simulate(HsmsHeader::select_rsp(packet.header.system));

    let client = f.client.clone();
    let function = f.function(1, 1);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(client.send_and_waitfor_response(&function));
    });

    // the request is on the wire, then the connection drops before the reply arrives
    f.expect_block(|b| b.header.stream == 1 && b.header.function == 1);
    f.connection.simulate_disconnect();

    let result = rx
        .recv_timeout(Duration::from_secs(2))
        .expect("send_and_waitfor_response still waiting after disconnect");
    assert!(result.is_none());
}

#[test]
fn active_select_req_sending_timeout() {
    let f = Fixture::with_timeouts(HsmsConnectMode::Active, Timeouts::default().t6(0.1));
    f.connection.simulate_connect();

    assert!(f.client.send_select_req().is_none());
}

#[test]
fn active_linktest_req_sending_timeout() {
    let f = Fixture::with_timeouts(HsmsConnectMode::Active, Timeouts::default().t6(0.1));
    f.connection.simulate_connect();

    assert!(f.client.send_linktest_req().is_none());
}

#[test]
fn active_deselect_req_sending_timeout() {
    let f = Fixture::with_timeouts(HsmsConnectMode::Active, Timeouts::default().t6(0.1));
    f.connection.simulate_connect();

    assert!(f.client.send_deselect_req().is_none());
}
