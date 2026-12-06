//! Port of tests/test_gem_handler.py

mod common;

use std::sync::{mpsc, Arc};
use std::time::Duration;

use common::*;
use secsgem::gem::{CommunicationState, GemHandler};

/// Run a blocking call in a thread, returning a receiver for its result.
fn spawn<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> mpsc::Receiver<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx
}

/// Wait for a thread started with [`spawn`] to finish (like `join(timeout)` + `assertFalse(is_alive())`).
fn join<T>(rx: mpsc::Receiver<T>, timeout: u64) -> T {
    rx.recv_timeout(Duration::from_secs(timeout))
        .expect("thread did not finish")
}

/// Test fixture (setUp / tearDown).
struct Fixture {
    protocol: Arc<MockProtocol>,
    client: Arc<GemHandler>,
}

impl Fixture {
    fn new() -> Self {
        let settings = MockSettings::new();
        let protocol = settings.protocol();
        let client = GemHandler::new(settings, true);
        client.enable();
        Self { protocol, client }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.client.disable();
    }
}

/// Tests of `GemHandlerPassiveGroup`, shared by all GEM handler types.
///
/// Expects a `Fixture` type with `protocol` and `client` fields in scope.
macro_rules! gem_handler_passive_group {
    () => {
        fn establish_communication(t: &Fixture) {
            t.protocol.simulate_connect();

            let packet = t.protocol.expect_function(13).expect("S1F13");

            t.protocol.simulate_function(
                &t.client
                    .stream_function_with(1, 14, secsgem::vlist![0])
                    .unwrap(),
                packet.header.system(),
            );
            common::assert_eventually(
                || t.client.communication_state().current(),
                CommunicationState::Communicating,
            );
        }

        #[test]
        fn constructor() {
            let t = Fixture::new();

            // cover debug output and serialize_data
            println!("{:?}", t.client);
        }

        #[test]
        fn enable_disable() {
            let t = Fixture::new();

            common::assert_eventually(
                || t.client.communication_state().current(),
                CommunicationState::NotCommunicating,
            );

            t.client.disable();

            common::assert_eventually(
                || t.client.communication_state().current(),
                CommunicationState::Disabled,
            );

            t.client.enable();

            common::assert_eventually(
                || t.client.communication_state().current(),
                CommunicationState::NotCommunicating,
            );
        }

        #[test]
        fn connection() {
            let t = Fixture::new();
            t.protocol.simulate_connect();

            common::assert_eventually(
                || t.client.communication_state().current(),
                CommunicationState::WaitCra,
            );
        }

        #[test]
        fn receiving_s01f13() {
            let t = Fixture::new();
            t.protocol.simulate_connect();

            common::assert_eventually(
                || t.client.communication_state().current(),
                CommunicationState::WaitCra,
            );

            let message = t.protocol.expect_function(13).expect("S1F13");

            assert_eq!(message.header.device_id(), 0x0);
            assert_eq!(message.header.stream(), 0x01);
            assert_eq!(message.header.function(), 0x0d);

            common::assert_eventually(
                || t.client.communication_state().current(),
                CommunicationState::WaitCra,
            );

            t.protocol.simulate_function(
                &t.client
                    .stream_function_with(1, 14, secsgem::vlist![0])
                    .unwrap(),
                message.header.system(),
            );

            common::assert_eventually(
                || t.client.communication_state().current(),
                CommunicationState::Communicating,
            );
        }

        #[test]
        fn sending_s01f13() {
            let t = Fixture::new();
            t.protocol.simulate_connect();

            common::assert_eventually(
                || t.client.communication_state().current(),
                CommunicationState::WaitCra,
            );

            let s01f13_received = t.protocol.expect_function(13).expect("S1F13");

            assert_eq!(s01f13_received.header.device_id(), 0x0);
            assert_eq!(s01f13_received.header.stream(), 0x01);
            assert_eq!(s01f13_received.header.function(), 0x0d);

            common::assert_eventually(
                || t.client.communication_state().current(),
                CommunicationState::WaitCra,
            );

            let system_id = 1;
            t.protocol
                .simulate_function(&t.client.stream_function(1, 13).unwrap(), system_id);

            common::assert_eventually(
                || t.client.communication_state().current(),
                CommunicationState::Communicating,
            );

            let packet = t.protocol.expect_system(system_id).expect("S1F14");

            assert_eq!(packet.header.device_id(), 0x0);
            assert_eq!(packet.header.stream(), 0x01);
            assert_eq!(packet.header.function(), 0x0e);

            common::assert_eventually(
                || t.client.communication_state().current(),
                CommunicationState::Communicating,
            );

            t.protocol.simulate_function(
                &t.client
                    .stream_function_with(1, 14, secsgem::vlist![0])
                    .unwrap(),
                s01f13_received.header.system(),
            );

            common::assert_eventually(
                || t.client.communication_state().current(),
                CommunicationState::Communicating,
            );
        }

        #[test]
        fn are_you_there_handler() {
            let t = Fixture::new();
            establish_communication(&t);

            let system_id = 1;
            t.protocol
                .simulate_function(&t.client.stream_function(1, 1).unwrap(), system_id);

            let message = t.protocol.expect_system(system_id).expect("S1F2");

            assert_eq!(message.header.device_id(), 0x0);
            assert_eq!(message.header.stream(), 1);
            assert_eq!(message.header.function(), 2);
        }

        #[test]
        fn establish_communication_handler() {
            let t = Fixture::new();
            establish_communication(&t);

            let system_id = 1;
            t.protocol
                .simulate_function(&t.client.stream_function(1, 13).unwrap(), system_id);

            let message = t.protocol.expect_system(system_id).expect("S1F14");

            assert_eq!(message.header.device_id(), 0x0);
            assert_eq!(message.header.stream(), 1);
            assert_eq!(message.header.function(), 14);
        }

        #[test]
        fn wait_for_communicating_already_communicating() {
            let t = Fixture::new();
            establish_communication(&t);

            assert!(t.client.waitfor_communicating(None));
        }

        #[test]
        fn wait_for_communicating() {
            let t = Fixture::new();

            let client = t.client.clone();
            let thread = spawn(move || client.waitfor_communicating(None));

            establish_communication(&t);

            assert!(join(thread, 1));
        }

        #[test]
        fn send_process_program() {
            let t = Fixture::new();
            establish_communication(&t);

            let ppid = "PPTEST";
            let ppbody = "1337QwErT";

            let client = t.client.clone();
            let thread = spawn(move || client.send_process_program(ppid, ppbody));

            let message = t.protocol.expect_stream(7).expect("S7F3");

            t.protocol.simulate_function(
                &t.client
                    .stream_function_with(7, 4, secsgem::secs::data_items::ACKC7::ACCEPTED)
                    .unwrap(),
                message.header.system(),
            );

            assert_eq!(
                join(thread, 10).unwrap(),
                secsgem::secs::data_items::ACKC7::ACCEPTED
            );

            assert_eq!(message.header.device_id(), 0x0);
            assert_eq!(message.header.stream(), 7);
            assert_eq!(message.header.function(), 3);

            let function = t.client.decode(Some(&message)).unwrap();

            assert_eq!(function.field("PPID").unwrap().get(), ppid);
            assert_eq!(function.field("PPBODY").unwrap().get(), ppbody);
        }

        #[test]
        fn request_process_program() {
            let t = Fixture::new();
            establish_communication(&t);

            let ppid = "PPTEST";
            let ppbody = "1337QwErT";

            let client = t.client.clone();
            let thread = spawn(move || client.request_process_program(ppid));

            let message = t.protocol.expect_stream(7).expect("S7F5");

            t.protocol.simulate_function(
                &t.client
                    .stream_function_with(
                        7,
                        6,
                        secsgem::vdict! {"PPID" => ppid, "PPBODY" => ppbody},
                    )
                    .unwrap(),
                message.header.system(),
            );

            let (received_ppid, received_ppbody) = join(thread, 1).unwrap();
            assert_eq!(received_ppid, ppid);
            assert_eq!(received_ppbody, ppbody);

            assert_eq!(message.header.device_id(), 0x0);
            assert_eq!(message.header.stream(), 7);
            assert_eq!(message.header.function(), 5);

            let function = t.client.decode(Some(&message)).unwrap();

            assert_eq!(function.get(), ppid);
        }
    };
}

// TestGemHandlerPassive
gem_handler_passive_group!();
