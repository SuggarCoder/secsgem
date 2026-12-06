//! Port of tests/test_gem_equipment_handler.py (plus the GemHandlerPassiveGroup of
//! tests/test_gem_handler.py applied to the equipment handler).

mod common;

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use common::*;
use secsgem::common::{Message, Protocol};
use secsgem::gem::{
    Alarm, CollectionEvent, CollectionEventId, CollectionEventLink, CollectionEventReport,
    CommunicationState, ControlState, DataValue, EquipmentConstant, EquipmentConstantId,
    GemEquipmentHandler, InitialControlState, OnlineControlState, RemoteCommand,
    RemoteCommandReply, StatusVariable, StatusVariableId,
};
use secsgem::secs::data_items::{ACKC5, ACKC7, ALCD, ALED, CPACK, HCACK, RSDA, RSDC};
use secsgem::secs::{Id, StreamFunction, Value, VarType, Variable};
use secsgem::{vdict, vlist};

// ------------------------------------------------------------------------------------------------
// helpers

type RemoteCommandParams = Vec<(String, Value)>;

// ------------------------------------------------------------------------------------------------

fn ids(items: &[Id]) -> Vec<Id> {
    items.to_vec()
}

fn item(function: &StreamFunction, index: usize) -> &Variable {
    function
        .at(index)
        .unwrap_or_else(|| panic!("missing item {index} in {function:?}"))
}

fn sub(var: &Variable, index: usize) -> Value {
    var.at(index)
        .unwrap_or_else(|| panic!("missing item {index} in {var:?}"))
        .get()
}

fn fld(function: &StreamFunction, name: &str) -> Value {
    function
        .field(name)
        .unwrap_or_else(|| panic!("missing field {name}"))
        .get()
}

/// The first S6F11 report variable: RPT[report].V[index].
fn report_value(function: &StreamFunction, report: usize, index: usize) -> Value {
    let rpt = function
        .field("RPT")
        .expect("RPT")
        .at(report)
        .expect("report");
    rpt.field("V").expect("V").at(index).expect("value").get()
}

fn report_id(function: &StreamFunction, report: usize) -> Value {
    let rpt = function
        .field("RPT")
        .expect("RPT")
        .at(report)
        .expect("report");
    rpt.field("RPTID").expect("RPTID").get()
}

struct Fixture {
    settings: Arc<MockSettings>,
    protocol: Arc<MockProtocol>,
    client: Arc<GemEquipmentHandler>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.client.disable();
    }
}

impl Fixture {
    /// Handler with the default control state (TestGemEquipmentHandlerPassive).
    fn passive() -> Self {
        let settings = MockSettings::new();
        let protocol = settings.protocol();
        let client = GemEquipmentHandler::new(settings.clone());
        client.enable();
        Self {
            settings,
            protocol,
            client,
        }
    }

    /// Handler starting EQUIPMENT_OFFLINE (TestGemEquipmentHandlerPassiveControlState).
    fn control_state() -> Self {
        let settings = MockSettings::new();
        let protocol = settings.protocol();
        let client = GemEquipmentHandler::with_control_state(
            settings.clone(),
            InitialControlState::EquipmentOffline,
            OnlineControlState::Remote,
        );
        client.enable();
        Self {
            settings,
            protocol,
            client,
        }
    }

    fn function(&self, stream: u8, function: u8, value: impl Into<Value>) -> StreamFunction {
        self.client
            .stream_function_with(stream, function, value)
            .unwrap()
    }

    fn establish_communication(&self) {
        self.protocol.simulate_connect();
        let packet = self.protocol.expect_function(13).expect("S1F13");
        let s1f14 = self.function(1, 14, vdict! {"COMMACK" => 0, "MDLN" => vlist![]});
        self.protocol
            .simulate_function(&s1f14, packet.header.system());
        common::assert_eventually(
            || self.client.communication_state().current(),
            CommunicationState::Communicating,
        );
    }

    fn decode(&self, message: &Message) -> StreamFunction {
        self.client.decode(Some(message)).unwrap()
    }

    /// Simulate a primary message from the host and return the decoded reply.
    fn send_request(&self, function: &StreamFunction) -> StreamFunction {
        let system = self.protocol.get_next_system_counter();
        self.protocol.simulate_function(function, system);

        let packet = self.protocol.expect_system(system).expect("response");
        assert_eq!(packet.header.device_id(), 0);
        assert_eq!(packet.header.stream(), function.stream());
        assert_eq!(packet.header.function(), function.function() + 1);

        self.decode(&packet)
    }

    fn request(&self, stream: u8, function: u8, value: impl Into<Value>) -> StreamFunction {
        let function = self.function(stream, function, value);
        self.send_request(&function)
    }

    /// Simulate the host's reply to the next message the equipment sends for the stream.
    fn reply_to_stream(&self, stream: u8, reply_function: u8, value: impl Into<Value>) -> Message {
        let packet = self
            .protocol
            .expect_stream(stream)
            .expect("message from equipment");
        let reply = self.function(stream, reply_function, value);
        self.protocol
            .simulate_function(&reply, packet.header.system());
        packet
    }

    /// Wait for S5F1 and acknowledge it.
    fn ack_alarm(&self) -> Message {
        let packet = self.protocol.expect_stream_function(5, 1).expect("S5F1");
        let reply = self.function(5, 2, ACKC5::ACCEPTED);
        self.protocol
            .simulate_function(&reply, packet.header.system());
        packet
    }

    /// Wait for S6F11 and acknowledge it.
    fn ack_event(&self) -> Message {
        self.reply_to_stream(6, 12, 0)
    }

    fn switch_online(&self, reply: Option<u8>) {
        let client = self.client.clone();
        let handle = thread::spawn(move || client.control_switch_online());

        let packet = self.protocol.expect_function(1).expect("S1F1");
        let response = match reply {
            Some(function) => self.client.stream_function(1, function).unwrap(),
            None => self.client.stream_function(1, 0).unwrap(),
        };
        self.protocol
            .simulate_function(&response, packet.header.system());

        handle.join().unwrap().unwrap();
    }

    fn run_alarm(&self, set: bool, alid: i64) -> thread::JoinHandle<secsgem::Result<()>> {
        let client = self.client.clone();
        thread::spawn(move || {
            if set {
                client.set_alarm(alid)
            } else {
                client.clear_alarm(alid)
            }
        })
    }

    fn alarm(&self, alid: i64) -> Alarm {
        self.client
            .data()
            .alarms
            .get(&Id::from(alid))
            .cloned()
            .expect("alarm")
    }

    // ---------------------------------------------------------------- setup

    fn setup_status_variables(&self, use_callback: bool) {
        let mut sv10 = StatusVariable::new(
            10,
            "sample1, numeric SVID, U4",
            "meters",
            VarType::U4,
            use_callback,
        );
        sv10.value = Value::from(123);
        let mut sv2 = StatusVariable::new(
            "SV2",
            "sample2, text SVID, String",
            "chars",
            VarType::String,
            use_callback,
        );
        sv2.value = Value::from("sample sv");
        self.client.add_status_variable(sv10);
        self.client.add_status_variable(sv2);
    }

    fn setup_data_values(&self, use_callback: bool) {
        let mut dv = DataValue::new(30, "sample1, numeric DV, U4", VarType::U4, use_callback);
        dv.value = Value::from(31337);
        self.client.add_data_value(dv);
    }

    fn setup_collection_events(&self) {
        self.client.add_collection_event(CollectionEvent::new(
            50,
            "test collection event",
            ids(&[Id::from(30)]),
        ));
    }

    fn setup_alarms(&self) {
        for (ceid, name) in [
            (100025, "test alarm on"),
            (200025, "test alarm off"),
            (100030, "test alarm 2 on"),
            (200030, "test alarm 2 off"),
        ] {
            self.client
                .add_collection_event(CollectionEvent::new(ceid, name, vec![]));
        }
        self.client.add_alarm(Alarm::new(
            25,
            "test alarm",
            "test text",
            ALCD::PERSONAL_SAFETY | ALCD::EQUIPMENT_SAFETY,
            100025,
            200025,
        ));
        self.client.add_alarm(Alarm::new(
            30,
            "test alarm 2",
            "test text 2",
            ALCD::PERSONAL_SAFETY | ALCD::EQUIPMENT_SAFETY,
            100030,
            200030,
        ));
    }

    fn setup_remote_commands(&self) {
        self.client
            .add_collection_event(CollectionEvent::new(5001, "TEST_RCMD complete", vec![]));
        self.client.add_remote_command(RemoteCommand::new(
            "TEST_RCMD",
            "test rcmd",
            vec!["TEST_PARAMETER".to_string()],
            5001,
        ));
    }

    fn setup_equipment_constants(&self, use_callback: bool) {
        let mut ec20 = EquipmentConstant::new(
            20,
            "sample1, numeric ECID, I4",
            0,
            500,
            50,
            "degrees",
            VarType::I4,
            use_callback,
        );
        ec20.value = Value::from(321);
        let mut ec2 = EquipmentConstant::new(
            "EC2",
            "sample2, text ECID, String",
            Value::None,
            Value::None,
            "",
            "chars",
            VarType::String,
            use_callback,
        );
        ec2.value = Value::from("sample ec");
        self.client.add_equipment_constant(ec20);
        self.client.add_equipment_constant(ec2);
    }

    // ---------------------------------------------------------------- requests

    fn send_ce_define_report(&self, rptid: impl Into<Value>, vid: Value) -> StreamFunction {
        self.request(2, 33, vdict! {"DATAID" => 100, "DATA" => vlist![vdict!{"RPTID" => rptid.into(), "VID" => vid}]})
    }

    fn send_ce_define_report_default(&self) -> StreamFunction {
        self.send_ce_define_report(1000, vlist![30])
    }

    fn send_ce_define_report_empty(&self) -> StreamFunction {
        self.request(2, 33, vdict! {"DATAID" => 100, "DATA" => vlist![]})
    }

    fn send_ce_link_report(&self, ceid: impl Into<Value>, rptid: Value) -> StreamFunction {
        self.request(2, 35, vdict! {"DATAID" => 100, "DATA" => vlist![vdict!{"CEID" => ceid.into(), "RPTID" => rptid}]})
    }

    fn send_ce_link_report_default(&self) -> StreamFunction {
        self.send_ce_link_report(50, vlist![1000])
    }

    fn send_ce_enable_report(&self, enable: bool, ceid: Value) -> StreamFunction {
        self.request(2, 37, vdict! {"CEED" => enable, "CEID" => ceid})
    }

    fn send_alarm_enable(&self, enable: bool, alid: i64) -> StreamFunction {
        let aled = if enable { ALED::ENABLE } else { ALED::DISABLE };
        self.request(5, 3, vdict! {"ALED" => aled, "ALID" => alid})
    }

    fn send_ce_request_report(&self, ceid: i64) -> StreamFunction {
        self.request(6, 15, ceid)
    }

    fn send_sv_namelist_request(&self, svs: Value) -> StreamFunction {
        self.request(1, 11, svs)
    }

    fn send_sv_request(&self, svs: Value) -> StreamFunction {
        self.request(1, 3, svs)
    }

    fn send_ec_namelist_request(&self, ecids: Value) -> StreamFunction {
        self.request(2, 29, ecids)
    }

    fn send_ec_request(&self, ecids: Value) -> StreamFunction {
        self.request(2, 13, ecids)
    }

    fn send_ec_update(&self, data: Value) -> StreamFunction {
        self.request(2, 15, data)
    }

    /// Define report 1000 with the clock, link it to the CE and enable the CE.
    fn register_clock_report_for(&self, ceid: impl Into<Value> + Clone) {
        let clock = Id::from(StatusVariableId::Clock);
        assert_eq!(self.send_ce_define_report(1000, vlist![clock]).get(), 0);
        assert_eq!(
            self.send_ce_link_report(ceid.clone(), vlist![1000]).get(),
            0
        );
        assert_eq!(
            self.send_ce_enable_report(true, vlist![ceid.into()]).get(),
            0
        );
    }

    fn registered_reports(&self) -> usize {
        self.client.data().registered_reports.len()
    }

    fn registered_collection_events(&self) -> usize {
        self.client.data().registered_collection_events.len()
    }

    fn ec_value(&self, ecid: impl Into<Id>) -> Value {
        self.client
            .data()
            .equipment_constants
            .get(&ecid.into())
            .expect("ec")
            .value
            .clone()
    }
}

// ------------------------------------------------------------------------------------------------
// entities
// ------------------------------------------------------------------------------------------------

#[test]
fn data_value_constructor_with_int() {
    let dv = DataValue::new(123, "TestDataValue", VarType::String, false);

    assert_eq!(dv.dvid, Id::from(123));
    assert_eq!(dv.name, "TestDataValue");
    assert_eq!(dv.value_type, VarType::String);
    assert!(!dv.use_callback);
    assert_eq!(dv.id_type(), VarType::U4);
}

#[test]
fn data_value_constructor_with_str() {
    let dv = DataValue::new("DV123", "TestDataValue", VarType::String, false);

    assert_eq!(dv.dvid, Id::from("DV123"));
    assert_eq!(dv.name, "TestDataValue");
    assert_eq!(dv.value_type, VarType::String);
    assert!(!dv.use_callback);
    assert_eq!(dv.id_type(), VarType::String);
}

#[test]
fn status_variable_constructor_with_int() {
    let sv = StatusVariable::new(123, "TestStatusVariable", "mm", VarType::String, false);

    assert_eq!(sv.svid, Id::from(123));
    assert_eq!(sv.name, "TestStatusVariable");
    assert_eq!(sv.unit, "mm");
    assert_eq!(sv.value_type, VarType::String);
    assert!(!sv.use_callback);
    assert_eq!(sv.id_type(), VarType::U4);
}

#[test]
fn status_variable_constructor_with_str() {
    let sv = StatusVariable::new("SV123", "TestStatusVariable", "mm", VarType::String, false);

    assert_eq!(sv.svid, Id::from("SV123"));
    assert_eq!(sv.name, "TestStatusVariable");
    assert_eq!(sv.unit, "mm");
    assert_eq!(sv.value_type, VarType::String);
    assert!(!sv.use_callback);
    assert_eq!(sv.id_type(), VarType::String);
}

#[test]
fn collection_event_constructor_with_int() {
    let ce = CollectionEvent::new(
        123,
        "TestCollectionEvent",
        vec![Id::from(123), Id::from("DV123")],
    );

    assert_eq!(ce.ceid, Id::from(123));
    assert_eq!(ce.name, "TestCollectionEvent");
    assert_eq!(ce.data_values, vec![Id::from(123), Id::from("DV123")]);
    assert_eq!(ce.id_type(), VarType::U4);
}

#[test]
fn collection_event_constructor_with_str() {
    let ce = CollectionEvent::new(
        "CE123",
        "TestCollectionEvent",
        vec![Id::from(123), Id::from("DV123")],
    );

    assert_eq!(ce.ceid, Id::from("CE123"));
    assert_eq!(ce.name, "TestCollectionEvent");
    assert_eq!(ce.data_values, vec![Id::from(123), Id::from("DV123")]);
    assert_eq!(ce.id_type(), VarType::String);
}

#[test]
fn collection_event_link_constructor() {
    let ce = CollectionEvent::new(
        123,
        "TestCollectionEvent",
        vec![Id::from(123), Id::from("DV123")],
    );
    let cel = CollectionEventLink::new(ce.clone(), vec![Id::from(1000)]);

    assert_eq!(cel.collection_event, ce);
    assert!(!cel.enabled);
    assert_eq!(cel.reports, vec![Id::from(1000)]);
}

#[test]
fn collection_event_report_constructor_with_int() {
    let cer = CollectionEventReport::new(123, vec![Id::from(123), Id::from("DV123")]);

    assert_eq!(cer.rptid, Id::from(123));
    assert_eq!(cer.vars, vec![Id::from(123), Id::from("DV123")]);
    assert_eq!(cer.id_type(), VarType::U4);
}

#[test]
fn collection_event_report_constructor_with_str() {
    let cer = CollectionEventReport::new("RPT123", vec![Id::from(123), Id::from("DV123")]);

    assert_eq!(cer.rptid, Id::from("RPT123"));
    assert_eq!(cer.vars, vec![Id::from(123), Id::from("DV123")]);
    assert_eq!(cer.id_type(), VarType::String);
}

#[test]
fn equipment_constant_constructor_with_int() {
    let ec = EquipmentConstant::new(
        123,
        "TestEquipmentConstant",
        0,
        100,
        50,
        "mm",
        VarType::U4,
        false,
    );

    assert_eq!(ec.ecid, Id::from(123));
    assert_eq!(ec.name, "TestEquipmentConstant");
    assert_eq!(ec.min_value, Some(Value::from(0)));
    assert_eq!(ec.max_value, Some(Value::from(100)));
    assert_eq!(ec.default_value, 50);
    assert_eq!(ec.unit, "mm");
    assert_eq!(ec.value_type, VarType::U4);
    assert!(!ec.use_callback);
    assert_eq!(ec.id_type(), VarType::U4);
}

#[test]
fn equipment_constant_constructor_with_str() {
    let ec = EquipmentConstant::new(
        "EC123",
        "TestEquipmentConstant",
        0,
        100,
        50,
        "mm",
        VarType::U4,
        false,
    );

    assert_eq!(ec.ecid, Id::from("EC123"));
    assert_eq!(ec.name, "TestEquipmentConstant");
    assert_eq!(ec.min_value, Some(Value::from(0)));
    assert_eq!(ec.max_value, Some(Value::from(100)));
    assert_eq!(ec.default_value, 50);
    assert_eq!(ec.unit, "mm");
    assert_eq!(ec.value_type, VarType::U4);
    assert!(!ec.use_callback);
    assert_eq!(ec.id_type(), VarType::String);
}

#[test]
fn alarm_constructor_with_int() {
    let alarm = Alarm::new(
        123,
        "TestAlarm",
        "TestAlarmText",
        ALCD::PERSONAL_SAFETY | ALCD::EQUIPMENT_SAFETY,
        100025,
        200025,
    );

    assert_eq!(alarm.alid, Id::from(123));
    assert_eq!(alarm.name, "TestAlarm");
    assert_eq!(alarm.text, "TestAlarmText");
    assert_eq!(alarm.code, ALCD::PERSONAL_SAFETY | ALCD::EQUIPMENT_SAFETY);
    assert_eq!(alarm.ce_on, Id::from(100025));
    assert_eq!(alarm.ce_off, Id::from(200025));
    assert_eq!(alarm.id_type(), VarType::U4);
}

#[test]
fn alarm_constructor_with_str() {
    let alarm = Alarm::new(
        "AL123",
        "TestAlarm",
        "TestAlarmText",
        ALCD::PERSONAL_SAFETY | ALCD::EQUIPMENT_SAFETY,
        100025,
        200025,
    );

    assert_eq!(alarm.alid, Id::from("AL123"));
    assert_eq!(alarm.name, "TestAlarm");
    assert_eq!(alarm.text, "TestAlarmText");
    assert_eq!(alarm.code, ALCD::PERSONAL_SAFETY | ALCD::EQUIPMENT_SAFETY);
    assert_eq!(alarm.ce_on, Id::from(100025));
    assert_eq!(alarm.ce_off, Id::from(200025));
    assert_eq!(alarm.id_type(), VarType::String);
}

#[test]
fn remote_command_constructor_with_int() {
    let rcmd = RemoteCommand::new(123, "TestRCMD", vec![], 100025);

    assert_eq!(rcmd.rcmd, Id::from(123));
    assert_eq!(rcmd.name, "TestRCMD");
    assert!(rcmd.params.is_empty());
    assert_eq!(rcmd.ce_finished, Id::from(100025));
    assert_eq!(rcmd.id_type(), VarType::U4);
}

#[test]
fn remote_command_constructor_with_str() {
    let rcmd = RemoteCommand::new("TEST_RCMD", "TestRCMD", vec![], 100025);

    assert_eq!(rcmd.rcmd, Id::from("TEST_RCMD"));
    assert_eq!(rcmd.name, "TestRCMD");
    assert!(rcmd.params.is_empty());
    assert_eq!(rcmd.ce_finished, Id::from(100025));
    assert_eq!(rcmd.id_type(), VarType::String);
}

// ------------------------------------------------------------------------------------------------
// TestGemEquipmentHandler
// ------------------------------------------------------------------------------------------------

fn handler(initial: InitialControlState, online: OnlineControlState) -> Arc<GemEquipmentHandler> {
    GemEquipmentHandler::with_control_state(MockSettings::new(), initial, online)
}

#[test]
fn control_initial_state_default() {
    let client = GemEquipmentHandler::new(MockSettings::new());

    assert_eq!(client.control_state().current(), ControlState::HostOffline);
}

#[test]
fn control_initial_state_equipment_offline() {
    let client = handler(
        InitialControlState::EquipmentOffline,
        OnlineControlState::Remote,
    );

    assert_eq!(
        client.control_state().current(),
        ControlState::EquipmentOffline
    );
}

#[test]
fn control_initial_state_host_offline() {
    let client = handler(InitialControlState::HostOffline, OnlineControlState::Remote);

    assert_eq!(client.control_state().current(), ControlState::HostOffline);
    assert_eq!(client.control_state_id(), 3);
}

#[test]
fn control_initial_state_online() {
    let client = handler(InitialControlState::Online, OnlineControlState::Remote);

    assert_eq!(client.control_state().current(), ControlState::OnlineRemote);
    assert_eq!(client.control_state_id(), 5);
}

#[test]
fn control_initial_state_online_local() {
    let client = handler(InitialControlState::Online, OnlineControlState::Local);

    assert_eq!(client.control_state().current(), ControlState::OnlineLocal);
}

#[test]
fn control_remote_to_local() {
    let client = handler(InitialControlState::Online, OnlineControlState::Remote);
    assert_eq!(client.control_state().current(), ControlState::OnlineRemote);

    client.control_switch_online_local().unwrap();

    assert_eq!(client.control_state().current(), ControlState::OnlineLocal);
}

#[test]
fn control_local_to_remote() {
    let client = handler(InitialControlState::Online, OnlineControlState::Local);
    assert_eq!(client.control_state().current(), ControlState::OnlineLocal);

    client.control_switch_online_remote().unwrap();

    assert_eq!(client.control_state().current(), ControlState::OnlineRemote);
}

#[test]
fn control_online_to_offline() {
    let client = handler(InitialControlState::Online, OnlineControlState::Local);
    assert_eq!(client.control_state().current(), ControlState::OnlineLocal);

    client.control_switch_offline().unwrap();

    assert_eq!(
        client.control_state().current(),
        ControlState::EquipmentOffline
    );
}

#[test]
fn sv_control_state_online_local() {
    let client = handler(InitialControlState::Online, OnlineControlState::Local);

    assert_eq!(client.control_state().current(), ControlState::OnlineLocal);
    assert_eq!(client.control_state_id(), 4);
}

// ------------------------------------------------------------------------------------------------
// TestGemEquipmentHandlerPassive (GemHandlerPassiveGroup)
// ------------------------------------------------------------------------------------------------

#[test]
fn passive_constructor() {
    let f = Fixture::passive();

    let repr = format!("{:?}", f.client);
    assert!(repr.contains("communicationState"), "{repr}");
    let _ = f.settings.clone();
}

#[test]
fn passive_enable_disable() {
    let f = Fixture::passive();

    common::assert_eventually(
        || f.client.communication_state().current(),
        CommunicationState::NotCommunicating,
    );

    f.client.disable();

    common::assert_eventually(
        || f.client.communication_state().current(),
        CommunicationState::Disabled,
    );

    f.client.enable();

    common::assert_eventually(
        || f.client.communication_state().current(),
        CommunicationState::NotCommunicating,
    );
}

#[test]
fn passive_connection() {
    let f = Fixture::passive();

    f.protocol.simulate_connect();

    common::assert_eventually(
        || f.client.communication_state().current(),
        CommunicationState::WaitCra,
    );
}

#[test]
fn passive_receiving_s01f13() {
    let f = Fixture::passive();

    f.protocol.simulate_connect();

    common::assert_eventually(
        || f.client.communication_state().current(),
        CommunicationState::WaitCra,
    );

    let message = f.protocol.expect_function(13).expect("S1F13");

    assert_eq!(message.header.device_id(), 0);
    assert_eq!(message.header.stream(), 1);
    assert_eq!(message.header.function(), 13);

    common::assert_eventually(
        || f.client.communication_state().current(),
        CommunicationState::WaitCra,
    );

    let s1f14 = f.function(1, 14, vdict! {"COMMACK" => 0, "MDLN" => vlist![]});
    f.protocol
        .simulate_function(&s1f14, message.header.system());

    common::assert_eventually(
        || f.client.communication_state().current(),
        CommunicationState::Communicating,
    );
}

#[test]
fn passive_sending_s01f13() {
    let f = Fixture::passive();

    f.protocol.simulate_connect();

    common::assert_eventually(
        || f.client.communication_state().current(),
        CommunicationState::WaitCra,
    );

    let s01f13_received = f.protocol.expect_function(13).expect("S1F13");

    assert_eq!(s01f13_received.header.device_id(), 0);
    assert_eq!(s01f13_received.header.stream(), 1);
    assert_eq!(s01f13_received.header.function(), 13);

    common::assert_eventually(
        || f.client.communication_state().current(),
        CommunicationState::WaitCra,
    );

    let system = f.protocol.get_next_system_counter();
    let s1f13 = f.function(1, 13, vlist![]);
    f.protocol.simulate_function(&s1f13, system);

    common::assert_eventually(
        || f.client.communication_state().current(),
        CommunicationState::Communicating,
    );

    let packet = f.protocol.expect_system(system).expect("S1F14");

    assert_eq!(packet.header.device_id(), 0);
    assert_eq!(packet.header.stream(), 1);
    assert_eq!(packet.header.function(), 14);

    common::assert_eventually(
        || f.client.communication_state().current(),
        CommunicationState::Communicating,
    );

    let s1f14 = f.function(1, 14, vdict! {"COMMACK" => 0, "MDLN" => vlist![]});
    f.protocol
        .simulate_function(&s1f14, s01f13_received.header.system());

    common::assert_eventually(
        || f.client.communication_state().current(),
        CommunicationState::Communicating,
    );
}

#[test]
fn passive_are_you_there_handler() {
    let f = Fixture::passive();
    f.establish_communication();

    let system = f.protocol.get_next_system_counter();
    f.protocol
        .simulate_function(&f.client.stream_function(1, 1).unwrap(), system);

    let message = f.protocol.expect_system(system).expect("S1F2");

    assert_eq!(message.header.device_id(), 0);
    assert_eq!(message.header.stream(), 1);
    assert_eq!(message.header.function(), 2);
}

#[test]
fn passive_establish_communication_handler() {
    let f = Fixture::passive();
    f.establish_communication();

    let system = f.protocol.get_next_system_counter();
    f.protocol
        .simulate_function(&f.function(1, 13, vlist![]), system);

    let message = f.protocol.expect_system(system).expect("S1F14");

    assert_eq!(message.header.device_id(), 0);
    assert_eq!(message.header.stream(), 1);
    assert_eq!(message.header.function(), 14);
}

#[test]
fn passive_wait_for_communicating_already_communicating() {
    let f = Fixture::passive();
    f.establish_communication();

    assert!(f.client.waitfor_communicating(None));
}

#[test]
fn passive_wait_for_communicating() {
    let f = Fixture::passive();

    let client = f.client.clone();
    let handle = thread::spawn(move || client.waitfor_communicating(Some(Duration::from_secs(5))));

    f.establish_communication();

    assert!(handle.join().unwrap());
}

#[test]
fn passive_send_process_program() {
    let f = Fixture::passive();
    f.establish_communication();

    let ppid = "PPTEST";
    let ppbody = "1337QwErT";

    let client = f.client.clone();
    let handle = thread::spawn(move || client.send_process_program(ppid, ppbody));

    let message = f.reply_to_stream(7, 4, ACKC7::ACCEPTED);

    let result = handle.join().unwrap().unwrap();
    assert_eq!(result, ACKC7::ACCEPTED);

    assert_eq!(message.header.device_id(), 0);
    assert_eq!(message.header.stream(), 7);
    assert_eq!(message.header.function(), 3);

    let function = f.decode(&message);

    assert_eq!(fld(&function, "PPID"), ppid);
    assert_eq!(fld(&function, "PPBODY"), ppbody);
}

#[test]
fn passive_request_process_program() {
    let f = Fixture::passive();
    f.establish_communication();

    let ppid = "PPTEST";
    let ppbody = "1337QwErT";

    let client = f.client.clone();
    let handle = thread::spawn(move || client.request_process_program(ppid));

    let message = f.reply_to_stream(7, 6, vdict! {"PPID" => ppid, "PPBODY" => ppbody});

    let (received_ppid, received_ppbody) = handle.join().unwrap().unwrap();
    assert_eq!(received_ppid, ppid);
    assert_eq!(received_ppbody, ppbody);

    assert_eq!(message.header.device_id(), 0);
    assert_eq!(message.header.stream(), 7);
    assert_eq!(message.header.function(), 5);

    let function = f.decode(&message);

    assert_eq!(function.get(), ppid);
}

// ------------------------------------------------------------------------------------------------
// TestGemEquipmentHandlerPassiveControlState
// ------------------------------------------------------------------------------------------------

#[test]
fn control_connect() {
    let f = Fixture::control_state();
    f.establish_communication();

    f.switch_online(Some(2));

    assert_eq!(
        f.client.control_state().current(),
        ControlState::OnlineRemote
    );
}

#[test]
fn control_connect_denied() {
    let f = Fixture::control_state();
    f.establish_communication();

    f.switch_online(None);

    assert_eq!(
        f.client.control_state().current(),
        ControlState::HostOffline
    );
}

#[test]
fn control_request_offline() {
    let f = Fixture::control_state();
    f.establish_communication();

    f.switch_online(Some(2));

    assert_eq!(
        f.client.control_state().current(),
        ControlState::OnlineRemote
    );

    let function = f.send_request(&f.client.stream_function(1, 15).unwrap());

    assert_eq!(function.get(), 0);

    assert_eq!(
        f.client.control_state().current(),
        ControlState::HostOffline
    );
}

#[test]
fn control_request_online() {
    let f = Fixture::control_state();
    f.establish_communication();

    f.switch_online(Some(2));

    assert_eq!(
        f.client.control_state().current(),
        ControlState::OnlineRemote
    );

    f.send_request(&f.client.stream_function(1, 15).unwrap());

    assert_eq!(
        f.client.control_state().current(),
        ControlState::HostOffline
    );

    let function = f.send_request(&f.client.stream_function(1, 17).unwrap());

    assert_eq!(function.get(), 0);

    assert_eq!(
        f.client.control_state().current(),
        ControlState::OnlineRemote
    );
}

#[test]
fn control_request_online_while_online() {
    let f = Fixture::control_state();
    f.establish_communication();

    f.switch_online(Some(2));

    assert_eq!(
        f.client.control_state().current(),
        ControlState::OnlineRemote
    );

    let function = f.send_request(&f.client.stream_function(1, 17).unwrap());

    assert_eq!(function.get(), 2);

    assert_eq!(
        f.client.control_state().current(),
        ControlState::OnlineRemote
    );
}

// ---------------------------------------------------------------- status variables

#[test]
fn status_variable_name_list_all() {
    let f = Fixture::control_state();
    f.setup_status_variables(false);
    f.establish_communication();

    let function = f.send_sv_namelist_request(vlist![]);

    let sv2 = function
        .children()
        .find(|x| sub(x, 0) == "SV2")
        .expect("SV2");
    assert_eq!(sub(sv2, 1), "sample2, text SVID, String");
    assert_eq!(sub(sv2, 2), "chars");

    let sv10 = function.children().find(|x| sub(x, 0) == 10).expect("SV10");
    assert_eq!(sub(sv10, 1), "sample1, numeric SVID, U4");
    assert_eq!(sub(sv10, 2), "meters");
}

#[test]
fn status_variable_name_list_limited() {
    let f = Fixture::control_state();
    f.setup_status_variables(false);
    f.establish_communication();

    let function = f.send_sv_namelist_request(vlist!["SV2", 10]);

    let sv2 = item(&function, 0);
    assert_eq!(sub(sv2, 0), "SV2");
    assert_eq!(sub(sv2, 1), "sample2, text SVID, String");
    assert_eq!(sub(sv2, 2), "chars");

    let sv10 = item(&function, 1);
    assert_eq!(sub(sv10, 0), 10);
    assert_eq!(sub(sv10, 1), "sample1, numeric SVID, U4");
    assert_eq!(sub(sv10, 2), "meters");
}

#[test]
fn status_variable_name_list_invalid() {
    let f = Fixture::control_state();
    f.setup_status_variables(false);
    f.establish_communication();

    let function = f.send_sv_namelist_request(vlist!["asdfg"]);

    let sv = item(&function, 0);
    assert_eq!(sub(sv, 0), "asdfg");
    assert_eq!(sub(sv, 1), "");
    assert_eq!(sub(sv, 2), "");
}

#[test]
fn status_variable_all() {
    let f = Fixture::control_state();
    f.setup_status_variables(false);
    f.establish_communication();

    let function = f.send_sv_request(vlist![]);

    assert!(function.children().any(|x| x.get() == 123));
    assert!(function.children().any(|x| x.get() == "sample sv"));
}

#[test]
fn status_variable_limited() {
    let f = Fixture::control_state();
    f.setup_status_variables(false);
    f.establish_communication();

    let function = f.send_sv_request(vlist!["SV2", 10]);

    assert_eq!(item(&function, 0).get(), "sample sv");
    assert_eq!(item(&function, 1).get(), 123);
}

#[test]
fn status_variable_with_callback() {
    let f = Fixture::control_state();
    f.setup_status_variables(true);
    f.establish_communication();

    let function = f.send_sv_request(vlist!["SV2", 10]);

    assert_eq!(item(&function, 0).get(), "sample sv");
    assert_eq!(item(&function, 1).get(), 123);
}

#[test]
fn status_variable_invalid() {
    let f = Fixture::control_state();
    f.setup_status_variables(false);
    f.establish_communication();

    let function = f.send_sv_request(vlist!["asdfg"]);

    assert_eq!(item(&function, 0).get(), vlist![]);
}

#[test]
fn status_variable_predefined_clock() {
    use chrono::{DateTime, Local, NaiveDateTime, TimeDelta};

    let f = Fixture::control_state();
    f.establish_communication();

    let delta = TimeDelta::seconds(5);
    let time_format = Id::from(EquipmentConstantId::TimeFormat);
    let clock = Id::from(StatusVariableId::Clock);

    // timeformat 0
    f.send_ec_update(vlist![
        vdict! {"ECID" => &time_format, "ECV" => Variable::u4(0).unwrap()}
    ]);
    let function = f.send_sv_request(vlist![&clock]);
    let equ_time = item(&function, 0).get();
    let now = Local::now().naive_local();
    let equ_datetime =
        NaiveDateTime::parse_from_str(equ_time.as_str().unwrap(), "%y%m%d%H%M%S").unwrap();
    assert!(
        now - delta < equ_datetime && equ_datetime < now + delta,
        "{equ_time}"
    );

    // timeformat 1
    f.send_ec_update(vlist![
        vdict! {"ECID" => &time_format, "ECV" => Variable::u4(1).unwrap()}
    ]);
    let function = f.send_sv_request(vlist![&clock]);
    let equ_time = item(&function, 0).get();
    let now = Local::now().naive_local();
    let text = equ_time.as_str().unwrap();
    assert_eq!(text.len(), 16, "{text}");
    let equ_datetime = NaiveDateTime::parse_from_str(&text[..14], "%Y%m%d%H%M%S").unwrap();
    assert!(
        now - delta < equ_datetime && equ_datetime < now + delta,
        "{equ_time}"
    );

    // timeformat 2
    f.send_ec_update(vlist![
        vdict! {"ECID" => &time_format, "ECV" => Variable::u4(2).unwrap()}
    ]);
    let function = f.send_sv_request(vlist![&clock]);
    let equ_time = item(&function, 0).get();
    let now = Local::now();
    let equ_datetime = DateTime::parse_from_rfc3339(equ_time.as_str().unwrap()).unwrap();
    assert!(
        now - delta < equ_datetime && equ_datetime < now + delta,
        "{equ_time}"
    );
}

#[test]
fn status_variable_predefined_events_enabled() {
    let f = Fixture::control_state();
    f.setup_data_values(false);
    f.setup_collection_events();
    f.establish_communication();

    f.send_ce_define_report_default();
    f.send_ce_link_report_default();
    f.send_ce_enable_report(true, vlist![50]);

    let function = f.send_sv_request(vlist![Id::from(StatusVariableId::EventsEnabled)]);

    assert_eq!(item(&function, 0).get(), vlist![50]);
}

#[test]
fn status_variable_predefined_alarms_enabled() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    let svid = Id::from(StatusVariableId::AlarmsEnabled);

    let function = f.send_sv_request(vlist![&svid]);
    assert_eq!(item(&function, 0).get(), vlist![]);

    f.send_alarm_enable(true, 25);

    let function = f.send_sv_request(vlist![&svid]);
    assert_eq!(item(&function, 0).get(), vlist![25]);
}

#[test]
fn status_variable_predefined_alarms_set() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    let svid = Id::from(StatusVariableId::AlarmsSet);

    let function = f.send_sv_request(vlist![&svid]);
    assert_eq!(item(&function, 0).get(), vlist![]);

    f.send_alarm_enable(true, 25);

    let handle = f.run_alarm(true, 25);
    f.ack_alarm();
    handle.join().unwrap().unwrap();

    let function = f.send_sv_request(vlist![&svid]);
    assert_eq!(item(&function, 0).get(), vlist![25]);

    let handle = f.run_alarm(false, 25);
    f.ack_alarm();
    handle.join().unwrap().unwrap();

    let function = f.send_sv_request(vlist![&svid]);
    assert_eq!(item(&function, 0).get(), vlist![]);
}

// ---------------------------------------------------------------- collection events

#[test]
fn collection_event_register_report() {
    let f = Fixture::control_state();
    f.setup_data_values(false);
    f.establish_communication();

    let oldlen = f.registered_reports();

    let function = f.send_ce_define_report_default();
    assert_eq!(function.get(), 0);

    assert_eq!(f.registered_reports(), oldlen + 1);
}

#[test]
fn collection_event_clear_reports() {
    let f = Fixture::control_state();
    f.setup_data_values(false);
    f.establish_communication();

    let function = f.send_ce_define_report_default();
    assert_eq!(function.get(), 0);

    assert!(f.registered_reports() > 0);

    let function = f.send_ce_define_report_empty();
    assert_eq!(function.get(), 0);

    assert_eq!(f.registered_reports(), 0);
}

#[test]
fn collection_event_remove_report() {
    let f = Fixture::control_state();
    f.setup_data_values(false);
    f.establish_communication();

    let oldlen = f.registered_reports();

    let function = f.send_ce_define_report_default();
    assert_eq!(function.get(), 0);

    assert!(f.registered_reports() > 0);

    let function = f.send_ce_define_report(1000, vlist![]);
    assert_eq!(function.get(), 0);

    assert_eq!(f.registered_reports(), oldlen);
}

#[test]
fn collection_event_remove_report_with_linked_ce() {
    let f = Fixture::control_state();
    f.setup_data_values(false);
    f.setup_collection_events();
    f.establish_communication();

    let oldlen_rpt = f.registered_reports();
    let oldlen_ce = f.registered_collection_events();

    assert_eq!(f.send_ce_define_report_default().get(), 0);
    assert_eq!(f.registered_reports(), oldlen_rpt + 1);

    assert_eq!(f.send_ce_link_report_default().get(), 0);
    assert_eq!(f.registered_collection_events(), oldlen_ce + 1);

    assert_eq!(f.send_ce_define_report(1000, vlist![]).get(), 0);

    assert_eq!(f.registered_reports(), oldlen_rpt);
    assert_eq!(f.registered_collection_events(), oldlen_ce);
}

#[test]
fn collection_event_register_report_with_invalid_vid() {
    let f = Fixture::control_state();
    f.establish_communication();

    let function = f.send_ce_define_report(1000, vlist![9876]);

    assert_eq!(function.get(), 4);
}

#[test]
fn collection_event_duplicate_register_report() {
    let f = Fixture::control_state();
    f.setup_data_values(false);
    f.establish_communication();

    assert_eq!(f.send_ce_define_report_default().get(), 0);
    assert_eq!(f.send_ce_define_report_default().get(), 3);
}

#[test]
fn collection_event_link_report() {
    let f = Fixture::control_state();
    f.setup_data_values(false);
    f.setup_collection_events();
    f.establish_communication();

    let oldlen_rpt = f.registered_reports();
    let oldlen_ce = f.registered_collection_events();

    assert_eq!(f.send_ce_define_report_default().get(), 0);
    assert_eq!(f.registered_reports(), oldlen_rpt + 1);

    assert_eq!(f.send_ce_link_report_default().get(), 0);
    assert_eq!(f.registered_collection_events(), oldlen_ce + 1);
}

#[test]
fn collection_event_link_report_unknown_ceid() {
    let f = Fixture::control_state();
    f.setup_data_values(false);
    f.establish_communication();

    let oldlen_rpt = f.registered_reports();

    assert_eq!(f.send_ce_define_report_default().get(), 0);
    assert_eq!(f.registered_reports(), oldlen_rpt + 1);

    assert_eq!(f.send_ce_link_report_default().get(), 4);
}

#[test]
fn collection_event_duplicate_link_report() {
    let f = Fixture::control_state();
    f.setup_data_values(false);
    f.setup_collection_events();
    f.establish_communication();

    let oldlen_rpt = f.registered_reports();
    let oldlen_ce = f.registered_collection_events();

    assert_eq!(f.send_ce_define_report_default().get(), 0);
    assert_eq!(f.registered_reports(), oldlen_rpt + 1);

    assert_eq!(f.send_ce_link_report_default().get(), 0);
    assert_eq!(f.registered_collection_events(), oldlen_ce + 1);

    assert_eq!(f.send_ce_link_report_default().get(), 3);
    assert_eq!(f.registered_collection_events(), oldlen_ce + 1);
}

#[test]
fn collection_event_link_report_unknown() {
    let f = Fixture::control_state();
    f.setup_data_values(false);
    f.setup_collection_events();
    f.establish_communication();

    let oldlen_ce = f.registered_collection_events();

    assert_eq!(f.send_ce_link_report_default().get(), 5);
    assert_eq!(f.registered_collection_events(), oldlen_ce);
}

#[test]
fn collection_event_unlink_report() {
    let f = Fixture::control_state();
    f.setup_data_values(false);
    f.setup_collection_events();
    f.establish_communication();

    let oldlen_rpt = f.registered_reports();
    let oldlen_ce = f.registered_collection_events();

    assert_eq!(f.send_ce_define_report_default().get(), 0);
    assert_eq!(f.registered_reports(), oldlen_rpt + 1);

    assert_eq!(f.send_ce_link_report_default().get(), 0);
    assert_eq!(f.registered_collection_events(), oldlen_ce + 1);

    assert_eq!(f.send_ce_link_report(50, vlist![]).get(), 0);
    assert_eq!(f.registered_collection_events(), oldlen_ce);
}

#[test]
fn collection_event_link_two_reports() {
    let f = Fixture::control_state();
    f.setup_data_values(false);
    f.setup_collection_events();
    f.establish_communication();

    let oldlen_rpt = f.registered_reports();
    let oldlen_ce = f.registered_collection_events();

    assert_eq!(f.send_ce_define_report_default().get(), 0);
    assert_eq!(f.registered_reports(), oldlen_rpt + 1);

    assert_eq!(f.send_ce_define_report(1001, vlist![30]).get(), 0);
    assert_eq!(f.registered_reports(), oldlen_rpt + 2);

    assert_eq!(f.send_ce_link_report_default().get(), 0);
    assert_eq!(f.registered_collection_events(), oldlen_ce + 1);

    assert_eq!(f.send_ce_link_report(50, vlist![1001]).get(), 0);
    assert_eq!(f.registered_collection_events(), oldlen_ce + 1);
}

#[test]
fn collection_event_enable_report() {
    let f = Fixture::control_state();
    f.setup_data_values(false);
    f.setup_collection_events();
    f.establish_communication();

    let oldlen_rpt = f.registered_reports();
    let oldlen_ce = f.registered_collection_events();

    assert_eq!(f.send_ce_define_report_default().get(), 0);
    assert_eq!(f.registered_reports(), oldlen_rpt + 1);

    assert_eq!(f.send_ce_link_report_default().get(), 0);
    assert_eq!(f.registered_collection_events(), oldlen_ce + 1);

    assert_eq!(f.send_ce_enable_report(true, vlist![50]).get(), 0);
}

#[test]
fn collection_event_enable_all_reports() {
    let f = Fixture::control_state();
    f.setup_data_values(false);
    f.setup_collection_events();
    f.establish_communication();

    let oldlen_rpt = f.registered_reports();
    let oldlen_ce = f.registered_collection_events();

    assert_eq!(f.send_ce_define_report_default().get(), 0);
    assert_eq!(f.registered_reports(), oldlen_rpt + 1);

    assert_eq!(f.send_ce_link_report_default().get(), 0);
    assert_eq!(f.registered_collection_events(), oldlen_ce + 1);

    assert_eq!(f.send_ce_enable_report(true, vlist![]).get(), 0);
}

#[test]
fn collection_event_enable_unlinked_report() {
    let f = Fixture::control_state();
    f.setup_data_values(false);
    f.setup_collection_events();
    f.establish_communication();

    let oldlen_rpt = f.registered_reports();

    assert_eq!(f.send_ce_define_report_default().get(), 0);
    assert_eq!(f.registered_reports(), oldlen_rpt + 1);

    assert_eq!(f.send_ce_enable_report(true, vlist![50]).get(), 1);
}

#[test]
fn collection_event_request_report() {
    let f = Fixture::control_state();
    f.setup_data_values(false);
    f.setup_collection_events();
    f.establish_communication();

    let oldlen_rpt = f.registered_reports();
    let oldlen_ce = f.registered_collection_events();

    assert_eq!(f.send_ce_define_report_default().get(), 0);
    assert_eq!(f.registered_reports(), oldlen_rpt + 1);

    assert_eq!(f.send_ce_link_report_default().get(), 0);
    assert_eq!(f.registered_collection_events(), oldlen_ce + 1);

    assert_eq!(f.send_ce_enable_report(true, vlist![50]).get(), 0);

    let function = f.send_ce_request_report(50);

    assert_eq!(fld(&function, "CEID"), 50);
    assert_eq!(report_id(&function, 0), 1000);
    assert_eq!(report_value(&function, 0, 0), 31337);
}

#[test]
fn collection_event_request_report_callback_sv() {
    let f = Fixture::control_state();
    f.setup_data_values(true);
    f.setup_collection_events();
    f.setup_status_variables(true);
    f.establish_communication();

    let oldlen_rpt = f.registered_reports();
    let oldlen_ce = f.registered_collection_events();

    assert_eq!(f.send_ce_define_report(1000, vlist![30, 10]).get(), 0);
    assert_eq!(f.registered_reports(), oldlen_rpt + 1);

    assert_eq!(f.send_ce_link_report_default().get(), 0);
    assert_eq!(f.registered_collection_events(), oldlen_ce + 1);

    assert_eq!(f.send_ce_enable_report(true, vlist![50]).get(), 0);

    let function = f.send_ce_request_report(50);

    assert_eq!(fld(&function, "CEID"), 50);
    assert_eq!(report_id(&function, 0), 1000);
    assert_eq!(report_value(&function, 0, 0), 31337);
    assert_eq!(report_value(&function, 0, 1), 123);
}

#[test]
fn collection_event_trigger() {
    let f = Fixture::control_state();
    f.setup_data_values(false);
    f.setup_collection_events();
    f.establish_communication();

    f.send_ce_define_report_default();
    f.send_ce_link_report_default();
    f.send_ce_enable_report(true, vlist![50]);

    f.client.trigger_collection_events(vec![Id::from(50)]);

    let packet = f.ack_event();

    assert_eq!(packet.header.device_id(), 0);
    assert_eq!(packet.header.stream(), 6);
    assert_eq!(packet.header.function(), 11);

    let function = f.decode(&packet);

    assert_eq!(fld(&function, "CEID"), 50);
    assert_eq!(report_id(&function, 0), 1000);
    assert_eq!(report_value(&function, 0, 0), 31337);
}

// ---------------------------------------------------------------- equipment constants

#[test]
fn equipment_constant_name_list_all() {
    let f = Fixture::control_state();
    f.setup_equipment_constants(false);
    f.establish_communication();

    let function = f.send_ec_namelist_request(vlist![]);

    let ec2 = function
        .children()
        .find(|x| sub(x, 0) == "EC2")
        .expect("EC2");
    assert_eq!(sub(ec2, 1), "sample2, text ECID, String");
    assert_eq!(sub(ec2, 2), "");
    assert_eq!(sub(ec2, 3), "");
    assert_eq!(sub(ec2, 4), "");
    assert_eq!(sub(ec2, 5), "chars");

    let ec20 = function.children().find(|x| sub(x, 0) == 20).expect("EC20");
    assert_eq!(sub(ec20, 1), "sample1, numeric ECID, I4");
    assert_eq!(sub(ec20, 2), 0);
    assert_eq!(sub(ec20, 3), 500);
    assert_eq!(sub(ec20, 4), 50);
    assert_eq!(sub(ec20, 5), "degrees");
}

#[test]
fn equipment_constant_name_list_limited() {
    let f = Fixture::control_state();
    f.setup_equipment_constants(false);
    f.establish_communication();

    let function = f.send_ec_namelist_request(vlist!["EC2", 20]);

    let ec2 = item(&function, 0);
    assert_eq!(sub(ec2, 0), "EC2");
    assert_eq!(sub(ec2, 1), "sample2, text ECID, String");
    assert_eq!(sub(ec2, 2), "");
    assert_eq!(sub(ec2, 3), "");
    assert_eq!(sub(ec2, 4), "");
    assert_eq!(sub(ec2, 5), "chars");

    let ec20 = item(&function, 1);
    assert_eq!(sub(ec20, 0), 20);
    assert_eq!(sub(ec20, 1), "sample1, numeric ECID, I4");
    assert_eq!(sub(ec20, 2), 0);
    assert_eq!(sub(ec20, 3), 500);
    assert_eq!(sub(ec20, 4), 50);
    assert_eq!(sub(ec20, 5), "degrees");
}

#[test]
fn equipment_constant_name_list_invalid() {
    let f = Fixture::control_state();
    f.setup_equipment_constants(false);
    f.establish_communication();

    let function = f.send_ec_namelist_request(vlist!["asdfg"]);

    let ec = item(&function, 0);
    assert_eq!(sub(ec, 0), "asdfg");
    for index in 1..6 {
        assert_eq!(sub(ec, index), "");
    }
}

#[test]
fn equipment_constant_get_all() {
    let f = Fixture::control_state();
    f.setup_equipment_constants(false);
    f.establish_communication();

    let function = f.send_ec_request(vlist![]);

    assert!(function.children().any(|x| x.get() == 321));
    assert!(function.children().any(|x| x.get() == "sample ec"));
}

#[test]
fn equipment_constant_get_limited() {
    let f = Fixture::control_state();
    f.setup_equipment_constants(false);
    f.establish_communication();

    let function = f.send_ec_request(vlist![20, "EC2"]);

    assert_eq!(item(&function, 0).get(), 321);
    assert_eq!(item(&function, 1).get(), "sample ec");
}

#[test]
fn equipment_constant_get_callback() {
    let f = Fixture::control_state();
    f.setup_equipment_constants(true);
    f.establish_communication();

    let function = f.send_ec_request(vlist![20, "EC2"]);

    assert_eq!(item(&function, 0).get(), 321);
    assert_eq!(item(&function, 1).get(), "sample ec");
}

#[test]
fn equipment_constant_get_invalid() {
    let f = Fixture::control_state();
    f.setup_equipment_constants(false);
    f.establish_communication();

    let function = f.send_ec_request(vlist!["asdfg"]);

    assert_eq!(item(&function, 0).get(), vlist![]);
}

#[test]
fn equipment_constant_set_limited() {
    let f = Fixture::control_state();
    f.setup_equipment_constants(false);
    f.establish_communication();

    let function = f.send_ec_update(vlist![
        vdict! {"ECID" => 20, "ECV" => Variable::i4(123).unwrap()},
        vdict! {"ECID" => "EC2", "ECV" => "ce elpmas"},
    ]);

    assert_eq!(function.get(), 0);

    assert_eq!(f.ec_value(20), 123);
    assert_eq!(f.ec_value("EC2"), "ce elpmas");
}

#[test]
fn equipment_constant_set_too_low() {
    let f = Fixture::control_state();
    f.setup_equipment_constants(false);
    f.establish_communication();

    let function = f.send_ec_update(vlist![
        vdict! {"ECID" => 20, "ECV" => Variable::i4(-1).unwrap()}
    ]);

    assert_eq!(function.get(), 3);

    assert_eq!(f.ec_value(20), 321);
}

#[test]
fn equipment_constant_set_too_high() {
    let f = Fixture::control_state();
    f.setup_equipment_constants(false);
    f.establish_communication();

    let function = f.send_ec_update(vlist![
        vdict! {"ECID" => 20, "ECV" => Variable::i4(501).unwrap()}
    ]);

    assert_eq!(function.get(), 3);

    assert_eq!(f.ec_value(20), 321);
}

#[test]
fn equipment_constant_set_callback() {
    let f = Fixture::control_state();
    f.setup_equipment_constants(true);
    f.establish_communication();

    let function = f.send_ec_update(vlist![
        vdict! {"ECID" => 20, "ECV" => Variable::i4(123).unwrap()},
        vdict! {"ECID" => "EC2", "ECV" => "ce elpmas"},
    ]);

    assert_eq!(function.get(), 0);

    assert_eq!(f.ec_value(20), 123);
    assert_eq!(f.ec_value("EC2"), "ce elpmas");
}

#[test]
fn equipment_constant_set_invalid() {
    let f = Fixture::control_state();
    f.setup_equipment_constants(false);
    f.establish_communication();

    let function = f.send_ec_update(vlist![vdict! {"ECID" => "asdfg", "ECV" => "ce elpmas"}]);

    assert_eq!(function.get(), 1);
}

#[test]
fn equipment_constant_predefined_establish_communication_timeout() {
    let f = Fixture::control_state();
    let ecid = Id::from(EquipmentConstantId::EstablishCommunicationsTimeout);
    f.client
        .data()
        .equipment_constants
        .get_mut(&ecid)
        .unwrap()
        .value = Value::from(10);

    f.establish_communication();

    let function = f.send_ec_request(vlist![&ecid]);
    assert_eq!(item(&function, 0).get(), 10);

    let function = f.send_ec_update(vlist![
        vdict! {"ECID" => &ecid, "ECV" => Variable::i4(20).unwrap()}
    ]);
    assert_eq!(function.get(), 0);

    assert_eq!(f.ec_value(ecid), 20);
}

#[test]
fn equipment_constant_predefined_time_format() {
    let f = Fixture::control_state();
    let ecid = Id::from(EquipmentConstantId::TimeFormat);
    f.client
        .data()
        .equipment_constants
        .get_mut(&ecid)
        .unwrap()
        .value = Value::from(1);

    f.establish_communication();

    let function = f.send_ec_request(vlist![&ecid]);
    assert_eq!(item(&function, 0).get(), 1);

    let function = f.send_ec_update(vlist![
        vdict! {"ECID" => &ecid, "ECV" => Variable::i4(0).unwrap()}
    ]);
    assert_eq!(function.get(), 0);

    assert_eq!(f.ec_value(ecid), 0);
}

// ---------------------------------------------------------------- alarms

#[test]
fn alarm_enable() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    assert!(!f.alarm(25).enabled);

    let function = f.send_alarm_enable(true, 25);

    assert_eq!(function.get(), ACKC5::ACCEPTED);
    assert!(f.alarm(25).enabled);
}

#[test]
fn alarm_enable_unknown() {
    let f = Fixture::control_state();
    f.establish_communication();

    let function = f.send_alarm_enable(true, 26);

    assert_eq!(function.get(), ACKC5::ERROR);
}

#[test]
fn alarm_disable() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    assert!(!f.alarm(25).enabled);

    let function = f.send_alarm_enable(true, 25);
    assert_eq!(function.get(), ACKC5::ACCEPTED);
    assert!(f.alarm(25).enabled);

    let function = f.send_alarm_enable(false, 25);
    assert_eq!(function.get(), ACKC5::ACCEPTED);
    assert!(!f.alarm(25).enabled);
}

#[test]
fn alarm_disable_unknown() {
    let f = Fixture::control_state();
    f.establish_communication();

    let function = f.send_alarm_enable(false, 26);

    assert_eq!(function.get(), ACKC5::ERROR);
}

#[test]
fn alarm_trigger_on() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    f.send_alarm_enable(true, 25);

    assert!(!f.alarm(25).set);

    let handle = f.run_alarm(true, 25);

    let packet = f.protocol.expect_function(1).expect("S5F1");

    assert_eq!(packet.header.device_id(), 0);
    assert_eq!(packet.header.stream(), 5);
    assert_eq!(packet.header.function(), 1);

    let function = f.decode(&packet);

    assert_eq!(
        fld(&function, "ALCD"),
        ALCD::PERSONAL_SAFETY | ALCD::EQUIPMENT_SAFETY | ALCD::ALARM_SET
    );
    assert_eq!(fld(&function, "ALID"), 25);
    assert_eq!(fld(&function, "ALTX"), "test text");

    f.protocol
        .simulate_function(&f.function(5, 2, ACKC5::ACCEPTED), packet.header.system());

    handle.join().unwrap().unwrap();

    assert!(f.alarm(25).set);
}

#[test]
fn alarm_trigger_off() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    f.send_alarm_enable(true, 25);

    assert!(!f.alarm(25).set);

    let handle = f.run_alarm(true, 25);
    f.ack_alarm();
    handle.join().unwrap().unwrap();

    assert!(f.alarm(25).set);

    let handle = f.run_alarm(false, 25);

    let packet = f.protocol.expect_function(1).expect("S5F1");

    assert_eq!(packet.header.device_id(), 0);
    assert_eq!(packet.header.stream(), 5);
    assert_eq!(packet.header.function(), 1);

    let function = f.decode(&packet);

    assert_eq!(
        fld(&function, "ALCD"),
        ALCD::PERSONAL_SAFETY | ALCD::EQUIPMENT_SAFETY
    );
    assert_eq!(fld(&function, "ALID"), 25);
    assert_eq!(fld(&function, "ALTX"), "test text");

    f.protocol
        .simulate_function(&f.function(5, 2, ACKC5::ACCEPTED), packet.header.system());

    handle.join().unwrap().unwrap();

    assert!(!f.alarm(25).set);
}

#[test]
fn alarm_trigger_on_disabled() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    assert!(!f.alarm(25).set);

    f.run_alarm(true, 25).join().unwrap().unwrap();

    assert!(f.alarm(25).set);
}

#[test]
fn alarm_trigger_off_disabled() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    assert!(!f.alarm(25).set);

    f.run_alarm(true, 25).join().unwrap().unwrap();

    assert!(f.alarm(25).set);

    f.run_alarm(false, 25).join().unwrap().unwrap();

    assert!(!f.alarm(25).set);
}

#[test]
fn alarm_trigger_already_on() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    f.send_alarm_enable(true, 25);

    assert!(!f.alarm(25).set);

    let handle = f.run_alarm(true, 25);
    f.ack_alarm();
    handle.join().unwrap().unwrap();

    assert!(f.alarm(25).set);

    f.run_alarm(true, 25).join().unwrap().unwrap();

    assert!(f.alarm(25).set);
}

#[test]
fn alarm_trigger_already_off() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    f.send_alarm_enable(true, 25);

    assert!(!f.alarm(25).set);

    f.run_alarm(false, 25).join().unwrap().unwrap();

    assert!(!f.alarm(25).set);
}

#[test]
fn alarm_trigger_on_collection_event_with_enabled_alarm() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    f.register_clock_report_for(100025);

    f.send_alarm_enable(true, 25);

    assert!(!f.alarm(25).set);

    let handle = f.run_alarm(true, 25);
    f.ack_alarm();
    let packet = f.ack_event();
    handle.join().unwrap().unwrap();

    assert_eq!(fld(&f.decode(&packet), "CEID"), 100025);
    assert!(f.alarm(25).set);
}

#[test]
fn alarm_trigger_on_collection_event() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    f.register_clock_report_for(100025);

    assert!(!f.alarm(25).set);

    let handle = f.run_alarm(true, 25);
    let packet = f.ack_event();
    handle.join().unwrap().unwrap();

    assert_eq!(fld(&f.decode(&packet), "CEID"), 100025);
    assert!(f.alarm(25).set);
}

#[test]
fn alarm_trigger_off_collection_event() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    f.register_clock_report_for(200025);

    f.send_alarm_enable(true, 25);

    assert!(!f.alarm(25).set);

    let handle = f.run_alarm(true, 25);
    f.ack_alarm();
    handle.join().unwrap().unwrap();

    assert!(f.alarm(25).set);

    let handle = f.run_alarm(false, 25);
    f.ack_alarm();
    let packet = f.ack_event();
    handle.join().unwrap().unwrap();

    assert_eq!(fld(&f.decode(&packet), "CEID"), 200025);
    assert!(!f.alarm(25).set);
}

#[test]
fn alarm_disabled_trigger_off_collection_event() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    f.register_clock_report_for(200025);

    assert!(!f.alarm(25).set);

    f.run_alarm(true, 25).join().unwrap().unwrap();

    assert!(f.alarm(25).set);

    let handle = f.run_alarm(false, 25);
    let packet = f.ack_event();
    handle.join().unwrap().unwrap();

    assert_eq!(fld(&f.decode(&packet), "CEID"), 200025);
    assert!(!f.alarm(25).set);
}

#[test]
fn alarm_trigger_already_on_collection_event() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    f.send_alarm_enable(true, 25);

    assert!(!f.alarm(25).set);

    let handle = f.run_alarm(true, 25);
    f.ack_alarm();
    handle.join().unwrap().unwrap();

    assert!(f.alarm(25).set);

    f.register_clock_report_for(100025);

    f.run_alarm(true, 25).join().unwrap().unwrap();

    assert!(f.alarm(25).set);
    // no further alarm report or collection event must be sent
    assert!(f
        .protocol
        .sent
        .expect(
            |m| m.header.stream() == 5 || m.header.stream() == 6,
            Duration::from_millis(200)
        )
        .is_none());
}

#[test]
fn alarm_trigger_already_off_collection_event() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    f.send_alarm_enable(true, 25);

    assert!(!f.alarm(25).set);

    f.register_clock_report_for(100025);

    f.run_alarm(false, 25).join().unwrap().unwrap();

    assert!(!f.alarm(25).set);
    assert!(f
        .protocol
        .sent
        .expect(
            |m| m.header.stream() == 5 || m.header.stream() == 6,
            Duration::from_millis(200)
        )
        .is_none());
}

#[test]
fn alarm_trigger_on_unknown() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    f.send_alarm_enable(true, 25);

    let result = f.client.set_alarm(26);
    assert!(
        matches!(result, Err(secsgem::Error::Value(_))),
        "{result:?}"
    );
}

#[test]
fn alarm_trigger_off_unknown() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    f.send_alarm_enable(true, 25);

    let result = f.client.clear_alarm(26);
    assert!(
        matches!(result, Err(secsgem::Error::Value(_))),
        "{result:?}"
    );
}

#[test]
fn alarm_list_all() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    let function = f.send_request(&f.client.stream_function(5, 5).unwrap());

    assert_eq!(function.len(), 2);

    let al25 = function.children().find(|x| sub(x, 1) == 25).expect("AL25");
    assert_eq!(sub(al25, 0), ALCD::PERSONAL_SAFETY | ALCD::EQUIPMENT_SAFETY);
    assert_eq!(sub(al25, 2), "test text");

    let al30 = function.children().find(|x| sub(x, 1) == 30).expect("AL30");
    assert_eq!(sub(al30, 0), ALCD::PERSONAL_SAFETY | ALCD::EQUIPMENT_SAFETY);
    assert_eq!(sub(al30, 2), "test text 2");
}

#[test]
fn alarm_list_single() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    let function = f.request(5, 5, vlist![25]);

    assert_eq!(function.len(), 1);

    let al25 = item(&function, 0);
    assert_eq!(sub(al25, 0), ALCD::PERSONAL_SAFETY | ALCD::EQUIPMENT_SAFETY);
    assert_eq!(sub(al25, 1), 25);
    assert_eq!(sub(al25, 2), "test text");
}

#[test]
fn alarm_list_enabled() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();

    f.send_alarm_enable(true, 25);

    let function = f.send_request(&f.client.stream_function(5, 7).unwrap());

    assert_eq!(function.len(), 1);

    let al25 = item(&function, 0);
    assert_eq!(sub(al25, 0), ALCD::PERSONAL_SAFETY | ALCD::EQUIPMENT_SAFETY);
    assert_eq!(sub(al25, 1), 25);
    assert_eq!(sub(al25, 2), "test text");
}

// ---------------------------------------------------------------- remote commands

#[test]
fn remote_command() {
    let f = Fixture::control_state();
    f.setup_remote_commands();
    f.establish_communication();

    f.register_clock_report_for(5001);

    let calls: Arc<Mutex<Vec<RemoteCommandParams>>> = Arc::default();
    let recorded = calls.clone();
    f.client
        .register_remote_command_callback("TEST_RCMD", move |_, params| {
            recorded.lock().unwrap().push(params.to_vec());
            HCACK::ACK
        });

    let function = f.request(
        2,
        41,
        vdict! {"RCMD" => "TEST_RCMD", "PARAMS" => vlist![vdict!{"CPNAME" => "TEST_PARAMETER", "CPVAL" => ""}]},
    );

    assert_eq!(fld(&function, "HCACK"), HCACK::ACK);

    let packet = f.ack_event();

    assert_eq!(packet.header.device_id(), 0);
    assert_eq!(packet.header.stream(), 6);
    assert_eq!(packet.header.function(), 11);

    let function = f.decode(&packet);

    assert_eq!(fld(&function, "CEID"), 5001);

    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0],
        vec![("TEST_PARAMETER".to_string(), Value::from(""))]
    );
}

#[test]
fn remote_command_unregistered_command() {
    let f = Fixture::control_state();
    f.establish_communication();

    let function = f.request(
        2,
        41,
        vdict! {"RCMD" => "UNKNOWN_RCMD", "PARAMS" => vlist![]},
    );

    assert_eq!(fld(&function, "HCACK"), HCACK::INVALID_COMMAND);
}

#[test]
fn remote_command_unregistered_callback() {
    let f = Fixture::control_state();
    f.setup_remote_commands();
    f.establish_communication();

    let function = f.request(2, 41, vdict! {"RCMD" => "TEST_RCMD", "PARAMS" => vlist![]});

    assert_eq!(fld(&function, "HCACK"), HCACK::INVALID_COMMAND);
}

#[test]
fn remote_command_unknown_parameter() {
    let f = Fixture::control_state();
    f.setup_remote_commands();
    f.establish_communication();

    let calls: Arc<Mutex<usize>> = Arc::default();
    let recorded = calls.clone();
    f.client
        .register_remote_command_callback("TEST_RCMD", move |_, _| {
            *recorded.lock().unwrap() += 1;
            HCACK::ACK
        });

    let function = f.request(
        2,
        41,
        vdict! {"RCMD" => "TEST_RCMD", "PARAMS" => vlist![vdict!{"CPNAME" => "INVALID_PARAMETER", "CPVAL" => ""}]},
    );

    assert_eq!(fld(&function, "HCACK"), HCACK::PARAMETER_INVALID);
    let params = function.field("PARAMS").unwrap();
    assert_eq!(params.len(), 1);
    assert_eq!(
        params.at(0).unwrap().field("CPNAME").unwrap().get(),
        "INVALID_PARAMETER"
    );
    assert_eq!(
        params.at(0).unwrap().field("CPACK").unwrap().get(),
        CPACK::PARAMETER_UNKNOWN
    );

    assert_eq!(*calls.lock().unwrap(), 0);
}

#[test]
fn remote_command_reply_from_callback() {
    let f = Fixture::control_state();
    f.setup_remote_commands();
    f.establish_communication();

    f.register_clock_report_for(5001);

    f.client
        .register_remote_command_callback("TEST_RCMD", |_, params| {
            RemoteCommandReply::new(HCACK::PARAMETER_INVALID)
                .with_parameter_error(params[0].0.clone(), CPACK::CPVAL_ILLEGAL_VALUE)
        });

    let function = f.request(
        2,
        41,
        vdict! {"RCMD" => "TEST_RCMD", "PARAMS" => vlist![vdict!{"CPNAME" => "TEST_PARAMETER", "CPVAL" => "999"}]},
    );

    assert_eq!(fld(&function, "HCACK"), HCACK::PARAMETER_INVALID);
    let params = function.field("PARAMS").unwrap();
    assert_eq!(params.len(), 1);
    assert_eq!(
        params.at(0).unwrap().field("CPNAME").unwrap().get(),
        "TEST_PARAMETER"
    );
    assert_eq!(
        params.at(0).unwrap().field("CPACK").unwrap().get(),
        CPACK::CPVAL_ILLEGAL_VALUE
    );

    // command was not executed, so the finished event must not be sent
    assert!(f
        .protocol
        .sent
        .expect(|m| m.header.stream() == 6, Duration::from_millis(200))
        .is_none());
}

#[test]
fn remote_command_finish_later() {
    let f = Fixture::control_state();
    f.setup_remote_commands();
    f.establish_communication();

    f.register_clock_report_for(5001);

    f.client
        .register_remote_command_callback("TEST_RCMD", |_, _| HCACK::ACK_FINISH_LATER);

    let function = f.request(2, 41, vdict! {"RCMD" => "TEST_RCMD", "PARAMS" => vlist![]});
    assert_eq!(fld(&function, "HCACK"), HCACK::ACK_FINISH_LATER);

    // the application triggers the finished event itself
    assert!(f
        .protocol
        .sent
        .expect(|m| m.header.stream() == 6, Duration::from_millis(200))
        .is_none());

    f.client.trigger_collection_events(vec![Id::from(5001)]);
    let packet = f.ack_event();
    assert_eq!(fld(&f.decode(&packet), "CEID"), 5001);
}

#[test]
fn remote_command_reply_sent_after_callback() {
    let f = Fixture::control_state();
    f.setup_remote_commands();
    f.establish_communication();

    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let release_rx = Mutex::new(release_rx);
    let started_tx = Mutex::new(started_tx);
    f.client
        .register_remote_command_callback("TEST_RCMD", move |_, _| {
            started_tx.lock().unwrap().send(()).unwrap();
            release_rx.lock().unwrap().recv().unwrap();
            HCACK::ACK
        });

    let system = f.protocol.get_next_system_counter();
    f.protocol.simulate_function(
        &f.function(2, 41, vdict! {"RCMD" => "TEST_RCMD", "PARAMS" => vlist![]}),
        system,
    );

    started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    // no reply while the command is executing
    assert!(f
        .protocol
        .sent
        .expect(|m| m.header.system() == system, Duration::from_millis(200))
        .is_none());
    release_tx.send(()).unwrap();

    let packet = f.protocol.expect_system(system).expect("S2F42");
    assert_eq!(packet.header.function(), 42);
    assert_eq!(fld(&f.decode(&packet), "HCACK"), HCACK::ACK);
}

fn remote_command_builtin(rcmd: &str, ceid: CollectionEventId) {
    let f = Fixture::control_state();
    f.setup_remote_commands();
    f.establish_communication();

    f.register_clock_report_for(Id::from(ceid));

    // without callback the command is denied
    let function = f.request(2, 41, vdict! {"RCMD" => rcmd, "PARAMS" => vlist![]});
    assert_eq!(fld(&function, "HCACK"), HCACK::INVALID_COMMAND);

    f.client
        .register_remote_command_callback(rcmd, |_, _| HCACK::ACK);

    let function = f.request(2, 41, vdict! {"RCMD" => rcmd, "PARAMS" => vlist![]});

    assert_eq!(fld(&function, "HCACK"), HCACK::ACK);

    let packet = f.ack_event();

    assert_eq!(packet.header.device_id(), 0);
    assert_eq!(packet.header.stream(), 6);
    assert_eq!(packet.header.function(), 11);

    let function = f.decode(&packet);

    assert_eq!(fld(&function, "CEID"), Value::from(Id::from(ceid)));
}

#[test]
fn remote_command_start() {
    remote_command_builtin("START", CollectionEventId::CmdStartDone);
}

#[test]
fn remote_command_stop() {
    remote_command_builtin("STOP", CollectionEventId::CmdStopDone);
}

// ---------------------------------------------------------------- send queue / spool

impl Fixture {
    /// Add collection events 61..=63, each linked to a report with the clock, and enable them.
    fn setup_ordered_events(&self) {
        for ceid in 61..=63 {
            self.client.add_collection_event(CollectionEvent::new(
                ceid,
                format!("ordered event {ceid}"),
                vec![],
            ));
        }
        let clock = Id::from(StatusVariableId::Clock);
        assert_eq!(self.send_ce_define_report(1000, vlist![clock]).get(), 0);
        for ceid in 61..=63 {
            assert_eq!(self.send_ce_link_report(ceid, vlist![1000]).get(), 0);
        }
        assert_eq!(self.send_ce_enable_report(true, vlist![]).get(), 0);
    }

    fn trigger(&self, ceids: &[i64]) {
        for ceid in ceids {
            self.client.trigger_collection_events(vec![Id::from(*ceid)]);
        }
    }

    /// Acknowledge the next n collection events, returning their CEIDs.
    fn ack_events(&self, n: usize) -> Vec<i128> {
        (0..n)
            .map(|_| {
                fld(&self.decode(&self.ack_event()), "CEID")
                    .as_int()
                    .unwrap()
            })
            .collect()
    }

    fn assert_nothing_sent(&self, stream: u8) {
        assert!(self
            .protocol
            .sent
            .expect(|m| m.header.stream() == stream, Duration::from_millis(200))
            .is_none());
    }

    fn reconnect(&self) {
        self.protocol.simulate_disconnect();
        common::assert_eventually(
            || self.client.communication_state().current() != CommunicationState::Communicating,
            true,
        );
    }
}

fn temp_spool(name: &str) -> std::path::PathBuf {
    let path =
        std::env::temp_dir().join(format!("secsgem-test-spool-{}-{name}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

#[test]
fn events_sent_in_order() {
    let f = Fixture::control_state();
    f.establish_communication();
    f.setup_ordered_events();

    f.trigger(&[61, 62, 63, 61]);

    // the next event is only sent when the previous one was acknowledged
    let first = f.ack_event();
    assert_eq!(fld(&f.decode(&first), "CEID"), 61);
    assert_eq!(f.ack_events(3), vec![62, 63, 61]);
    common::assert_eventually(|| f.client.spool_len(), 0);
}

#[test]
fn events_and_alarms_share_the_queue() {
    let f = Fixture::control_state();
    f.setup_alarms();
    f.establish_communication();
    f.setup_ordered_events();
    f.send_alarm_enable(true, 25);
    assert_eq!(f.send_ce_link_report(100025, vlist![1000]).get(), 0);
    assert_eq!(f.send_ce_enable_report(true, vlist![100025]).get(), 0);

    f.trigger(&[61]);
    f.client.set_alarm(25).unwrap();
    f.trigger(&[62]);

    assert_eq!(f.ack_events(1), vec![61]);
    let alarm = f.ack_alarm();
    assert_eq!(fld(&f.decode(&alarm), "ALID"), 25);
    assert_eq!(f.ack_events(2), vec![100025, 62]);
}

#[test]
fn events_queued_while_disconnected() {
    let f = Fixture::control_state();
    f.establish_communication();
    f.setup_ordered_events();
    f.reconnect();

    f.trigger(&[63, 62, 61]);
    f.assert_nothing_sent(6);
    assert_eq!(f.client.spool_len(), 3);

    f.establish_communication();
    assert_eq!(f.ack_events(3), vec![63, 62, 61]);
    common::assert_eventually(|| f.client.spool_len(), 0);
}

#[test]
fn event_resent_after_reconnect_when_not_acknowledged() {
    let f = Fixture::control_state();
    f.establish_communication();
    f.setup_ordered_events();

    f.trigger(&[61, 62]);
    // the connection drops before the host acknowledged the event
    let lost = f.protocol.expect_stream(6).expect("S6F11");
    assert_eq!(fld(&f.decode(&lost), "CEID"), 61);
    f.reconnect();

    f.establish_communication();
    assert_eq!(f.ack_events(2), vec![61, 62]);
}

#[test]
fn spool_file_survives_restart() {
    let path = temp_spool("restart");
    {
        let f = Fixture::control_state();
        assert_eq!(f.client.enable_spool(&path).unwrap(), 0);
        f.establish_communication();
        f.setup_ordered_events();
        f.reconnect();
        f.trigger(&[62, 61, 63]);
        assert_eq!(f.client.spool_len(), 3);
        f.client.disable();
    }

    let f = Fixture::control_state();
    assert_eq!(f.client.enable_spool(&path).unwrap(), 3);
    f.establish_communication();
    assert_eq!(f.ack_events(3), vec![62, 61, 63]);
    common::assert_eventually(|| std::fs::metadata(&path).unwrap().len(), 0);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn spool_held_until_s6f23_transmit() {
    let f = Fixture::control_state();
    f.client.set_spool_auto_transmit(false);
    f.establish_communication();
    f.setup_ordered_events();
    f.reconnect();

    f.trigger(&[61, 62]);
    f.establish_communication();
    // messages spooled while not communicating wait for the host's request, newer ones are
    // queued behind them
    f.trigger(&[63]);
    f.assert_nothing_sent(6);

    let reply = f.request(6, 23, RSDC::TRANSMIT);
    assert_eq!(reply.get(), RSDA::ACK);
    assert_eq!(f.ack_events(3), vec![61, 62, 63]);
    // the last message is removed from the queue after its reply was processed
    common::assert_eventually(|| f.client.spool_len(), 0);

    let reply = f.request(6, 23, RSDC::TRANSMIT);
    assert_eq!(reply.get(), RSDA::DENIED_NO_DATA);
}

#[test]
fn spool_purged_with_s6f23() {
    let f = Fixture::control_state();
    f.client.set_spool_auto_transmit(false);
    f.establish_communication();
    f.setup_ordered_events();
    f.reconnect();

    f.trigger(&[61, 62]);
    f.establish_communication();
    let reply = f.request(6, 23, RSDC::PURGE);
    assert_eq!(reply.get(), RSDA::ACK);
    assert_eq!(f.client.spool_len(), 0);
    f.assert_nothing_sent(6);

    // new events are sent directly again
    f.trigger(&[63]);
    assert_eq!(f.ack_events(1), vec![63]);
}

#[test]
fn spool_limit_discards_oldest() {
    let f = Fixture::control_state();
    f.client.set_spool_max_entries(2);
    f.establish_communication();
    f.setup_ordered_events();
    f.reconnect();

    f.trigger(&[61, 62, 63]);
    assert_eq!(f.client.spool_len(), 2);
    f.establish_communication();
    assert_eq!(f.ack_events(2), vec![62, 63]);
}

#[test]
fn event_without_reply_is_communication_failure() {
    let mut common = secsgem::common::CommonSettings::default();
    common.set_timeouts(secsgem::common::Timeouts::default().t3(0.3));
    common.set_establish_communication_timeout(0.2);
    let settings = MockSettings::with_common(common);
    let protocol = settings.protocol();
    let client = GemEquipmentHandler::with_control_state(
        settings.clone(),
        InitialControlState::EquipmentOffline,
        OnlineControlState::Remote,
    );
    client.enable();
    let f = Fixture {
        settings,
        protocol,
        client,
    };
    f.establish_communication();
    f.setup_ordered_events();

    f.trigger(&[61, 62]);
    // the host doesn't reply within T3
    let unanswered = f.protocol.expect_stream(6).expect("S6F11");
    assert_eq!(fld(&f.decode(&unanswered), "CEID"), 61);

    // GEM communication failure: the equipment establishes communication again ...
    let s1f13 = f.protocol.expect_stream_function(1, 13).expect("S1F13");
    let s1f14 = f.function(1, 14, vdict! {"COMMACK" => 0, "MDLN" => vlist![]});
    f.protocol.simulate_function(&s1f14, s1f13.header.system());

    // ... and sends the event again, followed by the next one
    assert_eq!(f.ack_events(2), vec![61, 62]);
}

// ---------------------------------------------------------------- clock / process programs

impl Fixture {
    /// Send a request and return the raw reply.
    fn request_raw(&self, stream: u8, function: u8, value: impl Into<Value>) -> Message {
        let system = self.protocol.get_next_system_counter();
        self.protocol
            .simulate_function(&self.function(stream, function, value), system);
        self.protocol.expect_system(system).expect("response")
    }

    fn request_header_only(&self, stream: u8, function: u8) -> StreamFunction {
        let function = self.client.stream_function(stream, function).unwrap();
        self.send_request(&function)
    }
}

#[test]
fn date_time_request() {
    let f = Fixture::control_state();
    f.establish_communication();
    let reply = f.request_header_only(2, 17);
    let text = reply.get();
    let parsed = secsgem::gem::parse_secs_time(text.as_str().unwrap()).unwrap();
    assert!((chrono::Local::now() - parsed).num_seconds().abs() < 5);
}

#[test]
fn date_time_set_without_callback_adjusts_clock() {
    let f = Fixture::control_state();
    f.establish_communication();

    let reply = f.request(2, 31, "2030010112000000");
    assert_eq!(reply.get(), secsgem::secs::data_items::TIACK::OK);
    let expected = secsgem::gem::parse_secs_time("2030010112000000").unwrap();
    assert!((f.client.clock() - expected).num_seconds().abs() < 5);

    // the clock status variable and S2F18 use the adjusted clock
    let reply = f.request_header_only(2, 17);
    assert!(reply.get().as_str().unwrap().starts_with("20300101"));

    let reply = f.request(2, 31, "not a time");
    assert_eq!(reply.get(), secsgem::secs::data_items::TIACK::NOT_DONE);
}

#[test]
fn date_time_set_with_callback() {
    let f = Fixture::control_state();
    f.establish_communication();
    let received = Arc::new(Mutex::new(Vec::new()));
    let recorded = received.clone();
    f.client.set_time_set_callback(move |_, time| {
        recorded.lock().unwrap().push(time);
        time.format("%Y").to_string() != "1999"
    });

    let reply = f.request(2, 31, "300102030405");
    assert_eq!(reply.get(), secsgem::secs::data_items::TIACK::OK);
    let reply = f.request(2, 31, "1999-01-01T00:00:00+00:00");
    assert_eq!(reply.get(), secsgem::secs::data_items::TIACK::NOT_DONE);

    let received = received.lock().unwrap();
    assert_eq!(
        received[0].format("%Y-%m-%d %H:%M:%S").to_string(),
        "2030-01-02 03:04:05"
    );
    assert_eq!(received.len(), 2);
    // system clock untouched when a callback is registered
    assert!(
        (f.client.clock() - chrono::Local::now())
            .num_seconds()
            .abs()
            < 5
    );
}

#[test]
fn parse_secs_time_formats() {
    use secsgem::gem::parse_secs_time;
    let fmt = |t: &str| {
        parse_secs_time(t)
            .unwrap()
            .format("%Y-%m-%d %H:%M:%S%.3f")
            .to_string()
    };
    assert_eq!(fmt("240501123000"), "2024-05-01 12:30:00.000");
    assert_eq!(fmt("2024050112300042"), "2024-05-01 12:30:00.420");
    let iso = parse_secs_time("2024-05-01T12:30:00Z").unwrap();
    assert_eq!(iso.timestamp(), 1714566600);
    assert!(parse_secs_time("2024-13-01").is_none());
    assert!(parse_secs_time("24050112300").is_none());
}

fn process_program_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("secsgem-test-pp-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn process_programs_without_store() {
    let f = Fixture::control_state();
    f.establish_communication();

    assert_eq!(f.request_header_only(7, 19).len(), 0);
    // denied: zero length list
    let reply = f.request_raw(7, 5, "RECIPE1");
    assert_eq!(reply.header.function(), 6);
    assert_eq!(reply.data, vec![0x01, 0x00]);
    let reply = f.request(7, 3, vdict! {"PPID" => "RECIPE1", "PPBODY" => "x"});
    assert_eq!(reply.get(), ACKC7::NO_PERMISSION);
    let reply = f.request(7, 17, vlist!["RECIPE1"]);
    assert_eq!(reply.get(), ACKC7::NO_PERMISSION);
}

#[test]
fn process_program_list_and_request() {
    let dir = process_program_dir("read");
    std::fs::write(dir.join("BAKE_180"), "T=180;t=3600").unwrap();
    std::fs::write(dir.join("BAKE_220"), "T=220;t=1800").unwrap();
    std::fs::write(dir.join("BINARY"), [0u8, 1, 255]).unwrap();

    let f = Fixture::control_state();
    f.client
        .set_process_program_store(Arc::new(secsgem::gem::DirectoryProcessPrograms::new(&dir)));
    f.establish_communication();

    // S7F19 current EPPD
    let reply = f.request_header_only(7, 19);
    let ppids: Vec<Value> = reply.children().map(|v| v.get()).collect();
    assert_eq!(
        ppids,
        vec![
            Value::from("BAKE_180"),
            Value::from("BAKE_220"),
            Value::from("BINARY")
        ]
    );

    // S7F5 process program request
    let reply = f.request(7, 5, "BAKE_220");
    assert_eq!(fld(&reply, "PPID"), "BAKE_220");
    assert_eq!(fld(&reply, "PPBODY"), "T=220;t=1800");

    let reply = f.request(7, 5, "BINARY");
    assert_eq!(
        reply.field("PPBODY").unwrap().get(),
        Value::Bytes(vec![0, 1, 255])
    );

    // unknown program: empty list
    let reply = f.request_raw(7, 5, "MISSING");
    assert_eq!(reply.data, vec![0x01, 0x00]);

    // read only: host can't store or delete
    let reply = f.request(7, 3, vdict! {"PPID" => "NEW", "PPBODY" => "x"});
    assert_eq!(reply.get(), ACKC7::NO_PERMISSION);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn process_program_send_and_delete() {
    let dir = process_program_dir("write");
    let f = Fixture::control_state();
    f.client.set_process_program_store(Arc::new(
        secsgem::gem::DirectoryProcessPrograms::new(&dir).writable(true),
    ));
    f.establish_communication();

    // S7F1 load inquire
    let reply = f.request(7, 1, vdict! {"PPID" => "BAKE_200", "LENGTH" => 12});
    assert_eq!(reply.get(), secsgem::secs::data_items::PPGNT::OK);
    let reply = f.request(7, 1, vdict! {"PPID" => "../escape", "LENGTH" => 12});
    assert_eq!(reply.get(), secsgem::secs::data_items::PPGNT::INVALID_PPID);

    // S7F3 send
    let reply = f.request(
        7,
        3,
        vdict! {"PPID" => "BAKE_200", "PPBODY" => "T=200;t=600"},
    );
    assert_eq!(reply.get(), ACKC7::ACCEPTED);
    assert_eq!(
        std::fs::read_to_string(dir.join("BAKE_200")).unwrap(),
        "T=200;t=600"
    );

    let reply = f.request(
        7,
        3,
        vdict! {"PPID" => "BIN", "PPBODY" => Value::Bytes(vec![7])},
    );
    assert_eq!(reply.get(), ACKC7::ACCEPTED);
    assert_eq!(std::fs::read(dir.join("BIN")).unwrap(), vec![7]);

    // S7F17 delete
    let reply = f.request(7, 17, vlist!["MISSING"]);
    assert_eq!(reply.get(), ACKC7::PPID_NOT_FOUND);
    let reply = f.request(7, 17, vlist!["BAKE_200"]);
    assert_eq!(reply.get(), ACKC7::ACCEPTED);
    assert!(!dir.join("BAKE_200").exists());
    let reply = f.request(7, 17, vlist![]);
    assert_eq!(reply.get(), ACKC7::ACCEPTED);
    assert_eq!(f.request_header_only(7, 19).len(), 0);
    std::fs::remove_dir_all(&dir).unwrap();
}

// ---------------------------------------------------------------- persistence

fn temp_state(name: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!(
        "secsgem-test-state-{}-{name}.json",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    path
}

#[test]
fn host_configuration_restored_after_restart() {
    let path = temp_state("restart");
    {
        let f = Fixture::control_state();
        f.setup_status_variables(false);
        f.setup_alarms();
        f.setup_equipment_constants(false);
        for ceid in 61..=63 {
            f.client
                .add_collection_event(CollectionEvent::new(ceid, "event", vec![]));
        }
        assert!(!f.client.enable_persistence(&path).unwrap());
        f.establish_communication();

        // host configuration
        assert_eq!(f.send_ce_define_report(1000, vlist![10, "SV2"]).get(), 0);
        assert_eq!(f.send_ce_link_report(62, vlist![1000]).get(), 0);
        assert_eq!(f.send_ce_link_report(63, vlist![1000]).get(), 0);
        assert_eq!(f.send_ce_enable_report(true, vlist![62]).get(), 0);
        f.send_alarm_enable(true, 25);
        assert_eq!(
            f.send_ec_update(vlist![vdict! {"ECID" => 20, "ECV" => 123}])
                .get(),
            0
        );
        f.client.disable();
    }

    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"rptid\""), "{text}");

    let f = Fixture::control_state();
    f.setup_status_variables(false);
    f.setup_alarms();
    f.setup_equipment_constants(false);
    for ceid in 61..=63 {
        f.client
            .add_collection_event(CollectionEvent::new(ceid, "event", vec![]));
    }
    assert!(f.client.enable_persistence(&path).unwrap());

    {
        let data = f.client.data();
        let report = data.registered_reports.get(&Id::from(1000)).unwrap();
        assert_eq!(report.vars, vec![Id::from(10), Id::from("SV2")]);
        assert!(
            data.registered_collection_events
                .get(&Id::from(62))
                .unwrap()
                .enabled
        );
        assert!(
            !data
                .registered_collection_events
                .get(&Id::from(63))
                .unwrap()
                .enabled
        );
        assert!(data.alarms.get(&Id::from(25)).unwrap().enabled);
        assert!(!data.alarms.get(&Id::from(26)).is_some_and(|a| a.enabled));
        assert_eq!(
            data.equipment_constants.get(&Id::from(20)).unwrap().value,
            123
        );
    }

    // events are reported without the host configuring them again
    f.establish_communication();
    f.trigger(&[62]);
    let event = f.decode(&f.ack_event());
    assert_eq!(fld(&event, "CEID"), 62);
    let reports = event.field("RPT").unwrap();
    assert_eq!(reports.len(), 1);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn persistence_skips_unknown_entries() {
    let path = temp_state("unknown");
    {
        let f = Fixture::control_state();
        f.setup_status_variables(false);
        f.setup_alarms();
        f.client.enable_persistence(&path).unwrap();
        f.establish_communication();
        f.setup_ordered_events();
        f.send_alarm_enable(true, 25);
        f.client.disable();
    }

    // restart without the alarms and the collection events
    let f = Fixture::control_state();
    f.setup_status_variables(false);
    assert!(f.client.enable_persistence(&path).unwrap());
    let data = f.client.data();
    assert!(data.registered_reports.get(&Id::from(1000)).is_some());
    assert!(data
        .registered_collection_events
        .get(&Id::from(61))
        .is_none());
    drop(data);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn persistence_rejects_invalid_file() {
    let path = temp_state("invalid");
    std::fs::write(&path, "not json").unwrap();
    let f = Fixture::control_state();
    assert!(f.client.enable_persistence(&path).is_err());
    std::fs::remove_file(&path).unwrap();
}
