//! Port of tests/test_gem_host_handler.py

mod common;

use std::sync::{mpsc, Arc};
use std::time::Duration;

use common::*;
use secsgem::common::{Message, Protocol};
use secsgem::gem::{CommunicationState, GemHostHandler};
use secsgem::secs::data_items::{
    ACKC5, ACKC7, ALCD, ALED, CPACK, DRACK, ERACK, HCACK, LRACK, OFLACK, ONLACK,
};
use secsgem::secs::{StreamFunction, Value};
use secsgem::{vdict, vlist};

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
    client: Arc<GemHostHandler>,
}

impl Fixture {
    fn new() -> Self {
        let settings = MockSettings::new();
        let protocol = settings.protocol();
        let client = GemHostHandler::new(settings);
        client.enable();
        Self { protocol, client }
    }

    fn create(&self, stream: u8, function: u8, value: impl Into<Value>) -> StreamFunction {
        self.client
            .stream_function_with(stream, function, value)
            .unwrap()
    }

    fn decode(&self, packet: &Message) -> StreamFunction {
        self.client.decode(Some(packet)).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.client.disable();
    }
}

fn assert_header(packet: &Message, stream: u8, function: u8) {
    assert_eq!(packet.header.device_id(), 0x0);
    assert_eq!(packet.header.stream(), stream);
    assert_eq!(packet.header.function(), function);
}

/// Get a nested value by path of keys / indices (like `function["DATA"][0]["RPTID"]`).
fn path(value: &Value, keys: &[&str]) -> Value {
    let mut current = value.clone();
    for key in keys {
        current = match key.parse::<usize>() {
            Ok(index) => current.at(index).cloned(),
            Err(_) => current.get(key).cloned(),
        }
        .unwrap_or_else(|| panic!("missing {key} in {current}"))
        .plain();
    }
    current
}

/// Copy of the `gem_handler_passive_group!` macro from tests/gem_handler.rs (Python imports
/// `GemHandlerPassiveGroup` from test_gem_handler).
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

// TestGemHostHandlerPassive
gem_handler_passive_group!();

#[test]
fn clear_collection_events() {
    let t = Fixture::new();
    establish_communication(&t);

    let client = t.client.clone();
    let thread = spawn(move || client.clear_collection_events());

    let packet = t.protocol.expect_function(37).expect("S2F37");
    assert_header(&packet, 2, 37);

    let function = t.decode(&packet);
    assert_eq!(function.field("CEED").unwrap().get(), false);
    assert_eq!(function.field("CEID").unwrap().get(), vlist![]);

    t.protocol
        .simulate_function(&t.create(2, 38, ERACK::ACCEPTED), packet.header.system());

    let packet = t.protocol.expect_function(33).expect("S2F33");
    assert_header(&packet, 2, 33);

    let function = t.decode(&packet);
    assert_eq!(function.field("DATAID").unwrap().get(), 0);
    assert_eq!(function.field("DATA").unwrap().get(), vlist![]);

    t.protocol
        .simulate_function(&t.create(2, 34, DRACK::ACK), packet.header.system());

    join(thread, 1).unwrap();
}

fn subscribe_collection_event(t: &Fixture, ceid: i64, dvs: Vec<Value>, report_id: i64) {
    let client = t.client.clone();
    let thread =
        spawn(move || client.subscribe_collection_event(ceid, dvs, Some(Value::from(report_id))));

    let packet = t.protocol.expect_function(33).expect("S2F33");
    t.protocol
        .simulate_function(&t.create(2, 34, DRACK::ACK), packet.header.system());

    let packet = t.protocol.expect_function(35).expect("S2F35");
    t.protocol
        .simulate_function(&t.create(2, 36, LRACK::ACK), packet.header.system());

    let packet = t.protocol.expect_function(37).expect("S2F37");
    t.protocol
        .simulate_function(&t.create(2, 38, ERACK::ACCEPTED), packet.header.system());

    join(thread, 1).unwrap();
}

#[test]
fn subscribe_collection_event_test() {
    let t = Fixture::new();
    establish_communication(&t);

    let client = t.client.clone();
    let thread = spawn(move || {
        client.subscribe_collection_event(10, vec![Value::from(20)], Some(Value::from(30)))
    });

    let packet = t.protocol.expect_function(33).expect("S2F33");
    assert_header(&packet, 2, 33);

    let function = t.decode(&packet).get();
    assert_eq!(path(&function, &["DATAID"]), 0);
    assert_eq!(path(&function, &["DATA", "0", "RPTID"]), 30);
    assert_eq!(path(&function, &["DATA", "0", "VID", "0"]), 20);

    t.protocol
        .simulate_function(&t.create(2, 34, DRACK::ACK), packet.header.system());

    let packet = t.protocol.expect_function(35).expect("S2F35");
    assert_header(&packet, 2, 35);

    let function = t.decode(&packet).get();
    assert_eq!(path(&function, &["DATAID"]), 0);
    assert_eq!(path(&function, &["DATA", "0", "CEID"]), 10);
    assert_eq!(path(&function, &["DATA", "0", "RPTID", "0"]), 30);

    t.protocol
        .simulate_function(&t.create(2, 36, LRACK::ACK), packet.header.system());

    let packet = t.protocol.expect_function(37).expect("S2F37");
    assert_header(&packet, 2, 37);

    let function = t.decode(&packet).get();
    assert_eq!(path(&function, &["CEED"]), true);
    assert_eq!(path(&function, &["CEID", "0"]), 10);

    t.protocol
        .simulate_function(&t.create(2, 36, LRACK::ACK), packet.header.system());

    join(thread, 1).unwrap();
}

#[test]
fn subscribe_collection_event_without_report_id() {
    let t = Fixture::new();
    establish_communication(&t);

    let client = t.client.clone();
    let thread = spawn(move || client.subscribe_collection_event(10, vec![Value::from(20)], None));

    let packet = t.protocol.expect_function(33).expect("S2F33");
    assert_header(&packet, 2, 33);

    let function = t.decode(&packet).get();
    assert_eq!(path(&function, &["DATAID"]), 0);
    assert_eq!(path(&function, &["DATA", "0", "VID", "0"]), 20);

    let rptid = path(&function, &["DATA", "0", "RPTID"]);

    t.protocol
        .simulate_function(&t.create(2, 34, DRACK::ACK), packet.header.system());

    let packet = t.protocol.expect_function(35).expect("S2F35");
    assert_header(&packet, 2, 35);

    let function = t.decode(&packet).get();
    assert_eq!(path(&function, &["DATAID"]), 0);
    assert_eq!(path(&function, &["DATA", "0", "CEID"]), 10);
    assert_eq!(path(&function, &["DATA", "0", "RPTID", "0"]), rptid);

    t.protocol
        .simulate_function(&t.create(2, 36, LRACK::ACK), packet.header.system());

    let packet = t.protocol.expect_function(37).expect("S2F37");
    assert_header(&packet, 2, 37);

    let function = t.decode(&packet).get();
    assert_eq!(path(&function, &["CEED"]), true);
    assert_eq!(path(&function, &["CEID", "0"]), 10);

    t.protocol
        .simulate_function(&t.create(2, 36, LRACK::ACK), packet.header.system());

    join(thread, 1).unwrap();
}

fn send_remote_command(params: Vec<(Value, Value)>) {
    let t = Fixture::new();
    establish_communication(&t);

    let client = t.client.clone();
    let thread = spawn(move || client.send_remote_command("RCMD", params));

    let packet = t.protocol.expect_function(41).expect("S2F41");
    assert_header(&packet, 2, 41);

    let function = t.decode(&packet).get();
    assert_eq!(path(&function, &["RCMD"]), "RCMD");
    assert_eq!(path(&function, &["PARAMS", "0", "CPNAME"]), "PARAM1");
    assert_eq!(path(&function, &["PARAMS", "0", "CPVAL"]), "PARAM1");
    assert_eq!(path(&function, &["PARAMS", "1", "CPNAME"]), "PARAM2");
    assert_eq!(path(&function, &["PARAMS", "1", "CPVAL"]), 2);

    let packetdata = vdict! {
        "HCACK" => HCACK::INVALID_COMMAND,
        "PARAMS" => vlist![
            vdict! {"CPNAME" => "PARAM1", "CPACK" => CPACK::CPVAL_ILLEGAL_VALUE},
            vdict! {"CPNAME" => "PARAM2", "CPACK" => CPACK::CPVAL_ILLEGAL_FORMAT}
        ]
    };
    t.protocol
        .simulate_function(&t.create(2, 42, packetdata), packet.header.system());

    let response = join(thread, 1).unwrap();
    assert_eq!(
        response.field("HCACK").unwrap().get(),
        HCACK::INVALID_COMMAND
    );
}

#[test]
fn send_remote_command_dict() {
    let params = vdict! {"PARAM1" => "PARAM1", "PARAM2" => 2};
    let Value::Dict(params) = params else {
        unreachable!()
    };
    send_remote_command(
        params
            .into_iter()
            .map(|(k, v)| (Value::from(k), v))
            .collect(),
    );
}

#[test]
fn send_remote_command_list() {
    send_remote_command(vec![
        (Value::from("PARAM1"), Value::from("PARAM1")),
        (Value::from("PARAM2"), Value::from(2)),
    ]);
}

#[test]
fn delete_process_programs() {
    let t = Fixture::new();
    establish_communication(&t);

    let client = t.client.clone();
    let thread =
        spawn(move || client.delete_process_programs(vec![Value::from("PP1"), Value::from("PP2")]));

    let packet = t.protocol.expect_function(17).expect("S7F17");
    assert_header(&packet, 7, 17);

    let function = t.decode(&packet);
    assert_eq!(function.at(0).unwrap().get(), "PP1");
    assert_eq!(function.at(1).unwrap().get(), "PP2");

    t.protocol
        .simulate_function(&t.create(7, 18, ACKC7::ACCEPTED), packet.header.system());

    assert_eq!(join(thread, 1).unwrap(), ACKC7::ACCEPTED);
}

#[test]
fn get_process_program_list() {
    let t = Fixture::new();
    establish_communication(&t);

    let client = t.client.clone();
    let thread = spawn(move || client.get_process_program_list());

    let packet = t.protocol.expect_function(19).expect("S7F19");
    assert_header(&packet, 7, 19);

    t.protocol.simulate_function(
        &t.create(7, 20, vlist!["PP1", "PP2"]),
        packet.header.system(),
    );

    assert_eq!(join(thread, 1).unwrap(), vlist!["PP1", "PP2"]);
}

#[test]
fn go_online() {
    let t = Fixture::new();
    establish_communication(&t);

    let client = t.client.clone();
    let thread = spawn(move || client.go_online());

    let packet = t.protocol.expect_function(17).expect("S1F17");
    assert_header(&packet, 1, 17);

    t.protocol
        .simulate_function(&t.create(1, 18, ONLACK::ACCEPTED), packet.header.system());

    assert_eq!(join(thread, 1).unwrap(), ONLACK::ACCEPTED);
}

#[test]
fn go_offline() {
    let t = Fixture::new();
    establish_communication(&t);

    let client = t.client.clone();
    let thread = spawn(move || client.go_offline());

    let packet = t.protocol.expect_function(15).expect("S1F15");
    assert_header(&packet, 1, 15);

    t.protocol
        .simulate_function(&t.create(1, 16, OFLACK::ACK), packet.header.system());

    assert_eq!(join(thread, 1).unwrap(), OFLACK::ACK);
}

#[test]
fn enable_alarm() {
    let t = Fixture::new();
    establish_communication(&t);

    let client = t.client.clone();
    let thread = spawn(move || client.enable_alarm(25));

    let packet = t.protocol.expect_function(3).expect("S5F3");
    assert_header(&packet, 5, 3);

    let function = t.decode(&packet);
    assert_eq!(function.field("ALED").unwrap().get(), ALED::ENABLE);
    assert_eq!(function.field("ALID").unwrap().get(), 25);

    t.protocol
        .simulate_function(&t.create(5, 4, ACKC5::ACCEPTED), packet.header.system());

    assert_eq!(join(thread, 1).unwrap(), ACKC5::ACCEPTED);
}

#[test]
fn disable_alarm() {
    let t = Fixture::new();
    establish_communication(&t);

    let client = t.client.clone();
    let thread = spawn(move || client.disable_alarm(25));

    let packet = t.protocol.expect_function(3).expect("S5F3");
    assert_header(&packet, 5, 3);

    let function = t.decode(&packet);
    assert_eq!(function.field("ALED").unwrap().get(), ALED::DISABLE);
    assert_eq!(function.field("ALID").unwrap().get(), 25);

    t.protocol
        .simulate_function(&t.create(5, 4, ACKC5::ACCEPTED), packet.header.system());

    assert_eq!(join(thread, 1).unwrap(), ACKC5::ACCEPTED);
}

#[test]
fn list_alarms_all() {
    let t = Fixture::new();
    establish_communication(&t);

    let client = t.client.clone();
    let thread = spawn(move || client.list_alarms(vec![]));

    let packet = t.protocol.expect_function(5).expect("S5F5");
    assert_header(&packet, 5, 5);

    let function = t.decode(&packet);
    assert_eq!(function.get(), vlist![]);

    t.protocol
        .simulate_function(&t.create(5, 6, vlist![]), packet.header.system());

    join(thread, 1).unwrap();
}

#[test]
fn list_alarm_single() {
    let t = Fixture::new();
    establish_communication(&t);

    let client = t.client.clone();
    let thread = spawn(move || client.list_alarms(vec![Value::from(25)]));

    let packet = t.protocol.expect_function(5).expect("S5F5");
    assert_header(&packet, 5, 5);

    let function = t.decode(&packet);
    assert_eq!(function.get(), vlist![25]);

    t.protocol.simulate_function(
        &t.create(
            5,
            6,
            vlist![vdict! {"ALCD" => 0, "ALID" => 25, "ALTX" => "sampleText"}],
        ),
        packet.header.system(),
    );

    join(thread, 1).unwrap();
}

#[test]
fn list_alarms_enabled() {
    let t = Fixture::new();
    establish_communication(&t);

    let client = t.client.clone();
    let thread = spawn(move || client.list_enabled_alarms());

    let packet = t.protocol.expect_function(7).expect("S5F7");
    assert_header(&packet, 5, 7);

    t.protocol
        .simulate_function(&t.create(5, 8, vlist![]), packet.header.system());

    join(thread, 1).unwrap();
}

#[test]
fn receive_alarm() {
    let t = Fixture::new();
    establish_communication(&t);

    let system_id = t.protocol.get_next_system_counter();
    t.protocol.simulate_function(
        &t.create(
            5,
            1,
            vdict! {"ALCD" => ALCD::PERSONAL_SAFETY | ALCD::ALARM_SET, "ALID" => 100, "ALTX" => "text"},
        ),
        system_id,
    );

    let packet = t.protocol.expect_system(system_id).expect("S5F2");
    assert_header(&packet, 5, 2);

    let function = t.decode(&packet);
    assert_eq!(function.get(), ACKC5::ACCEPTED);
}

#[test]
fn receive_terminal() {
    let t = Fixture::new();
    establish_communication(&t);

    let system_id = t.protocol.get_next_system_counter();
    t.protocol.simulate_function(
        &t.create(10, 1, vdict! {"TID" => 1, "TEXT" => "HALLO"}),
        system_id,
    );

    let packet = t.protocol.expect_system(system_id).expect("S10F2");
    assert_header(&packet, 10, 2);

    let function = t.decode(&packet);
    assert_eq!(function.get(), 0);
}

#[test]
fn collection_event_receiving() {
    let t = Fixture::new();
    establish_communication(&t);

    subscribe_collection_event(&t, 10, vec![Value::from(20), Value::from(21)], 30);

    let system_id = t.protocol.get_next_system_counter();
    t.protocol.simulate_function(
        &t.create(
            6,
            11,
            vdict! {"DATAID" => 0, "CEID" => 10, "RPT" => vlist![vdict! {"RPTID" => 30, "V" => vlist!["1", 2]}]},
        ),
        system_id,
    );

    let packet = t.protocol.expect_system(system_id).expect("S6F12");
    assert_header(&packet, 6, 12);

    let function = t.decode(&packet);
    assert_eq!(function.get(), 0);
}
