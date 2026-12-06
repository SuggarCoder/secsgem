//! Port of tests/test_secs_handler.py

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use common::*;
use secsgem::common::{GenericHeader, Header, Message, Protocol, Settings};
use secsgem::secs::data_items::{ACKC10, DRACK, EAC, ERACK};
use secsgem::secs::{SecsHandler, Value, Variable};
use secsgem::{vdict, vlist, Error};

/// Run a blocking call in a thread, returning a receiver for its result.
fn spawn<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> mpsc::Receiver<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx
}

/// Wait for a thread started with [`spawn`] to finish (like `join(1)` + `assertFalse(is_alive())`).
fn join<T>(rx: mpsc::Receiver<T>) -> T {
    rx.recv_timeout(Duration::from_secs(1))
        .expect("thread did not finish")
}

fn new_client() -> (Arc<MockSettings>, Arc<MockProtocol>, Arc<SecsHandler>) {
    let settings = MockSettings::new();
    let protocol = settings.protocol();
    let client = SecsHandler::new(settings.clone());
    (settings, protocol, client)
}

// ---------------------------------------------------------------------------------------------
// TestSecsHandler
// ---------------------------------------------------------------------------------------------

#[test]
fn secs_decode() {
    let (settings, protocol, client) = new_client();

    let function = client
        .stream_function_with(1, 2, vlist!["MDLN", "SOFTREV"])
        .unwrap();
    let packet = protocol.create_message_for_function(&function, 0).unwrap();

    let function = settings
        .streams_functions()
        .decode_message(Some(&packet))
        .unwrap();

    assert_eq!(function.stream(), 1);
    assert_eq!(function.function(), 2);
    assert_eq!(function.at(0).unwrap().get(), "MDLN");
    assert_eq!(function.at(1).unwrap().get(), "SOFTREV");
}

#[test]
fn secs_decode_none() {
    let (settings, _protocol, _client) = new_client();

    let result = settings.streams_functions().decode_message(None);
    assert!(matches!(result, Err(Error::Value(_))));
}

#[test]
fn secs_decode_invalid_stream() {
    let (settings, _protocol, _client) = new_client();

    let packet = Message::new(
        Header::Generic(GenericHeader::new(0, 0, 99, 1, false)),
        vec![],
    );

    let result = settings.streams_functions().decode_message(Some(&packet));
    assert!(matches!(result, Err(Error::Value(_))));
}

#[test]
fn secs_decode_invalid_function() {
    let (settings, _protocol, _client) = new_client();

    let packet = Message::new(
        Header::Generic(GenericHeader::new(0, 0, 1, 99, false)),
        vec![],
    );

    let result = settings.streams_functions().decode_message(Some(&packet));
    assert!(matches!(result, Err(Error::Value(_))));
}

#[test]
fn stream_function() {
    let (_settings, _protocol, client) = new_client();

    let function = client.stream_function(1, 1).unwrap();

    assert_eq!(function.stream(), 1);
    assert_eq!(function.function(), 1);
}

#[test]
fn stream_function_invalid_stream() {
    let (_settings, _protocol, client) = new_client();

    match client.stream_function(99, 1) {
        Err(Error::Key(msg)) => assert_eq!(msg, "Undefined function requested: S99F01"),
        other => panic!("unexpected result {other:?}"),
    }
}

#[test]
fn stream_function_invalid_function() {
    let (_settings, _protocol, client) = new_client();

    match client.stream_function(1, 99) {
        Err(Error::Key(msg)) => assert_eq!(msg, "Undefined function requested: S01F99"),
        other => panic!("unexpected result {other:?}"),
    }
}

// ---------------------------------------------------------------------------------------------
// TestSecsHandlerPassive
// ---------------------------------------------------------------------------------------------

struct Passive {
    protocol: Arc<MockProtocol>,
    client: Arc<SecsHandler>,
}

impl Passive {
    fn new() -> Self {
        let (_settings, protocol, client) = new_client();
        client.enable();
        Self { protocol, client }
    }

    fn create(
        &self,
        stream: u8,
        function: u8,
        value: impl Into<Value>,
    ) -> secsgem::secs::StreamFunction {
        self.client
            .stream_function_with(stream, function, value)
            .unwrap()
    }
}

impl Drop for Passive {
    fn drop(&mut self) {
        self.client.disable();
    }
}

fn assert_header(packet: &Message, stream: u8, function: u8) {
    assert_eq!(packet.header.device_id(), 0);
    assert_eq!(packet.header.stream(), stream);
    assert_eq!(packet.header.function(), function);
}

#[test]
fn stream_function_receiving() {
    let t = Passive::new();
    t.protocol.simulate_connect();

    t.client.register_stream_function(1, 1, |handler, packet| {
        handler.send_response(&handler.stream_function(1, 2)?, packet.header.system());
        Ok(None)
    });

    // send s01e01
    let system_id = t.protocol.get_next_system_counter();
    t.protocol
        .simulate_function(&t.client.stream_function(1, 1).unwrap(), system_id);

    let packet = t.protocol.expect_system(system_id).expect("response");
    assert_header(&packet, 1, 2);
}

#[test]
fn stream_function_sending() {
    let t = Passive::new();
    t.protocol.simulate_connect();

    let client = t.client.clone();
    let function = t.client.stream_function(1, 1).unwrap();
    let thread = spawn(move || client.send_and_waitfor_response(&function));

    let packet = t.protocol.expect_function(1).expect("S1F1");
    assert_header(&packet, 1, 1);

    t.protocol.simulate_function(
        &t.client.stream_function(1, 2).unwrap(),
        packet.header.system(),
    );

    assert!(join(thread).is_some());
}

#[test]
fn stream_function_receiving_unhandled_function() {
    let t = Passive::new();
    t.protocol.simulate_connect();

    let system_id = t.protocol.get_next_system_counter();
    t.protocol
        .simulate_function(&t.client.stream_function(1, 1).unwrap(), system_id);

    let packet = t.protocol.expect_system(system_id).expect("S9F5");
    assert_header(&packet, 9, 5);
}

#[test]
fn stream_function_receiving_excepting_callback() {
    let t = Passive::new();
    t.protocol.simulate_connect();

    t.client
        .register_stream_function(1, 1, |_, _| Err(Error::Value("testException".to_string())));

    let system_id = t.protocol.get_next_system_counter();
    t.protocol
        .simulate_function(&t.client.stream_function(1, 1).unwrap(), system_id);

    let packet = t.protocol.expect_system(system_id).expect("abort");
    assert_header(&packet, 1, 0);
}

#[test]
fn disable_ceids() {
    let t = Passive::new();
    t.protocol.simulate_connect();

    let client = t.client.clone();
    let thread = spawn(move || client.disable_ceids());

    let packet = t.protocol.expect_function(37).expect("S2F37");
    assert_header(&packet, 2, 37);

    let function = t.client.decode(Some(&packet)).unwrap();
    assert_eq!(function.field("CEED").unwrap().get(), false);
    assert_eq!(function.field("CEID").unwrap().get(), vlist![]);

    t.protocol
        .simulate_function(&t.create(2, 38, ERACK::ACCEPTED), packet.header.system());

    assert!(join(thread).unwrap().is_some());
}

#[test]
fn disable_ceid_reports() {
    let t = Passive::new();
    t.protocol.simulate_connect();

    let client = t.client.clone();
    let thread = spawn(move || client.disable_ceid_reports());

    let packet = t.protocol.expect_function(33).expect("S2F33");
    assert_header(&packet, 2, 33);

    let function = t.client.decode(Some(&packet)).unwrap();
    assert_eq!(function.field("DATAID").unwrap().get(), 0);
    assert_eq!(function.field("DATA").unwrap().get(), vlist![]);

    t.protocol
        .simulate_function(&t.create(2, 34, DRACK::ACK), packet.header.system());

    assert!(join(thread).unwrap().is_some());
}

#[test]
fn list_svs_all() {
    let t = Passive::new();
    t.protocol.simulate_connect();

    let client = t.client.clone();
    let thread = spawn(move || client.list_svs(Vec::<Value>::new()));

    let packet = t.protocol.expect_function(11).expect("S1F11");
    assert_header(&packet, 1, 11);

    let function = t.client.decode(Some(&packet)).unwrap();
    assert_eq!(function.get(), vlist![]);

    t.protocol.simulate_function(
        &t.create(
            1,
            12,
            vlist![vdict! {"SVID" => 1, "SVNAME" => "SV1", "UNITS" => "mm"}],
        ),
        packet.header.system(),
    );

    join(thread).unwrap();
}

#[test]
fn list_svs_specific() {
    let t = Passive::new();
    t.protocol.simulate_connect();

    let client = t.client.clone();
    let thread = spawn(move || client.list_svs(vlist![1]));

    let packet = t.protocol.expect_function(11).expect("S1F11");
    assert_header(&packet, 1, 11);

    let function = t.client.decode(Some(&packet)).unwrap();
    assert_eq!(function.get(), vlist![1]);

    t.protocol.simulate_function(
        &t.create(
            1,
            12,
            vlist![vdict! {"SVID" => 1, "SVNAME" => "SV1", "UNITS" => "mm"}],
        ),
        packet.header.system(),
    );

    join(thread).unwrap();
}

#[test]
fn request_svs() {
    let t = Passive::new();
    t.protocol.simulate_connect();

    let client = t.client.clone();
    let thread = spawn(move || client.request_svs(vlist![1]));

    let packet = t.protocol.expect_function(3).expect("S1F3");
    assert_header(&packet, 1, 3);

    let function = t.client.decode(Some(&packet)).unwrap();
    assert_eq!(function.get(), vlist![1]);

    t.protocol
        .simulate_function(&t.create(1, 4, vlist![1337]), packet.header.system());

    assert_eq!(join(thread).unwrap().get(), vlist![1337]);
}

#[test]
fn request_sv() {
    let t = Passive::new();
    t.protocol.simulate_connect();

    let client = t.client.clone();
    let thread = spawn(move || client.request_sv(1));

    let packet = t.protocol.expect_function(3).expect("S1F3");
    assert_header(&packet, 1, 3);

    let function = t.client.decode(Some(&packet)).unwrap();
    assert_eq!(function.get(), vlist![1]);

    t.protocol
        .simulate_function(&t.create(1, 4, vlist![1337]), packet.header.system());

    assert_eq!(join(thread).unwrap(), 1337);
}

fn ec_list_response() -> Value {
    vlist![vdict! {
        "ECID" => 1,
        "ECNAME" => "EC1",
        "ECMIN" => Variable::u1(0).unwrap(),
        "ECMAX" => Variable::u1(100).unwrap(),
        "ECDEF" => Variable::u1(50).unwrap(),
        "UNITS" => "mm"
    }]
}

#[test]
fn list_ecs_all() {
    let t = Passive::new();
    t.protocol.simulate_connect();

    let client = t.client.clone();
    let thread = spawn(move || client.list_ecs(Vec::<Value>::new()));

    let packet = t.protocol.expect_function(29).expect("S2F29");
    assert_header(&packet, 2, 29);

    let function = t.client.decode(Some(&packet)).unwrap();
    assert_eq!(function.get(), vlist![]);

    t.protocol
        .simulate_function(&t.create(2, 30, ec_list_response()), packet.header.system());

    join(thread).unwrap();
}

#[test]
fn list_ecs_specific() {
    let t = Passive::new();
    t.protocol.simulate_connect();

    let client = t.client.clone();
    let thread = spawn(move || client.list_ecs(vlist![1]));

    let packet = t.protocol.expect_function(29).expect("S2F29");
    assert_header(&packet, 2, 29);

    let function = t.client.decode(Some(&packet)).unwrap();
    assert_eq!(function.get(), vlist![1]);

    t.protocol
        .simulate_function(&t.create(2, 30, ec_list_response()), packet.header.system());

    join(thread).unwrap();
}

#[test]
fn request_ecs() {
    let t = Passive::new();
    t.protocol.simulate_connect();

    let client = t.client.clone();
    let thread = spawn(move || client.request_ecs(vlist![1]));

    let packet = t.protocol.expect_function(13).expect("S2F13");
    assert_header(&packet, 2, 13);

    let function = t.client.decode(Some(&packet)).unwrap();
    assert_eq!(function.get(), vlist![1]);

    t.protocol
        .simulate_function(&t.create(2, 14, vlist![1337]), packet.header.system());

    assert_eq!(join(thread).unwrap().get(), vlist![1337]);
}

#[test]
fn request_ec() {
    let t = Passive::new();
    t.protocol.simulate_connect();

    let client = t.client.clone();
    let thread = spawn(move || client.request_ec(1));

    let packet = t.protocol.expect_function(13).expect("S2F13");
    assert_header(&packet, 2, 13);

    let function = t.client.decode(Some(&packet)).unwrap();
    assert_eq!(function.get(), vlist![1]);

    t.protocol
        .simulate_function(&t.create(2, 14, vlist![1337]), packet.header.system());

    join(thread).unwrap();
}

#[test]
fn set_ecs() {
    let t = Passive::new();
    t.protocol.simulate_connect();

    let client = t.client.clone();
    let thread = spawn(move || client.set_ecs(vlist![vlist![1, "1337"]]));

    let packet = t.protocol.expect_function(15).expect("S2F15");
    assert_header(&packet, 2, 15);

    let function = t.client.decode(Some(&packet)).unwrap();
    assert_eq!(
        function.get(),
        vlist![vdict! {"ECID" => 1, "ECV" => "1337"}]
    );

    t.protocol
        .simulate_function(&t.create(2, 16, EAC::ACK), packet.header.system());

    assert_eq!(join(thread).unwrap(), EAC::ACK);
}

#[test]
fn set_ec() {
    let t = Passive::new();
    t.protocol.simulate_connect();

    let client = t.client.clone();
    let thread = spawn(move || client.set_ec(1, 1337));

    let packet = t.protocol.expect_function(15).expect("S2F15");
    assert_header(&packet, 2, 15);

    let function = t.client.decode(Some(&packet)).unwrap();
    assert_eq!(function.get(), vlist![vdict! {"ECID" => 1, "ECV" => 1337}]);

    t.protocol
        .simulate_function(&t.create(2, 16, EAC::ACK), packet.header.system());

    assert_eq!(join(thread).unwrap(), EAC::ACK);
}

#[test]
fn send_equipment_terminal() {
    let t = Passive::new();
    t.protocol.simulate_connect();

    let client = t.client.clone();
    let thread = spawn(move || client.send_equipment_terminal(0, "Hello World"));

    let packet = t.protocol.expect_function(3).expect("S10F3");
    assert_header(&packet, 10, 3);

    let function = t.client.decode(Some(&packet)).unwrap();
    assert_eq!(function.field("TID").unwrap().get(), 0);
    assert_eq!(function.field("TEXT").unwrap().get(), "Hello World");

    t.protocol
        .simulate_function(&t.create(10, 4, ACKC10::ACCEPTED), packet.header.system());

    assert!(join(thread).unwrap().is_some());
}

#[test]
fn are_you_there() {
    let t = Passive::new();
    t.protocol.simulate_connect();

    let client = t.client.clone();
    let thread = spawn(move || client.are_you_there());

    let packet = t.protocol.expect_function(1).expect("S1F1");
    assert_header(&packet, 1, 1);

    t.protocol
        .simulate_function(&t.create(1, 2, vlist![]), packet.header.system());

    assert!(join(thread).unwrap().is_some());
}

#[test]
fn unhandeled_function_callback() {
    let t = Passive::new();
    t.protocol.simulate_connect();

    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    t.client.register_stream_function(1, 2, move |_, _| {
        counter.fetch_add(1, Ordering::SeqCst);
        Ok(None)
    });

    let system_id = t.protocol.get_next_system_counter();
    t.protocol
        .simulate_function(&t.create(1, 2, vlist![]), system_id);

    common::assert_eventually(|| calls.load(Ordering::SeqCst), 1);
    assert_eq!(t.protocol.sent.len(), 0);
}

#[test]
fn exception_function_callback() {
    let t = Passive::new();
    t.protocol.simulate_connect();

    t.client
        .register_stream_function(1, 2, |_, _| Err(Error::Value("testException".to_string())));

    let system_id = t.protocol.get_next_system_counter();
    t.protocol
        .simulate_function(&t.create(1, 2, vlist![]), system_id);
}

#[test]
fn unregister_stream_function_callback() {
    let t = Passive::new();

    t.client.register_stream_function(0, 0, |_, _| Ok(None));
    assert!(t.client.has_callback(0, 0));

    t.client.unregister_stream_function(0, 0);
    assert!(!t.client.has_callback(0, 0));
}
