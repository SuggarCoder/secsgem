//! GEM host and equipment talking to each other over HSMS on localhost.

use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use secsgem::common::{DeviceType, Timeouts};
use secsgem::gem::{CollectionEvent, GemEquipmentHandler, GemHostHandler, StatusVariableId};
use secsgem::hsms::{HsmsConnectMode, HsmsSettings};
use secsgem::secs::data_items::HCACK;
use secsgem::secs::{Id, Value};

const TIMEOUT: Duration = Duration::from_secs(10);

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Short connect separation time, the equipment may try to connect before the host listens.
fn timeouts() -> Timeouts {
    Timeouts::default().t5(1.0).t3(10.0)
}

struct Pair {
    host: Arc<GemHostHandler>,
    equipment: Arc<GemEquipmentHandler>,
}

impl Pair {
    fn new() -> Self {
        let _ = env_logger::builder().is_test(true).try_init();
        let port = free_port();
        let host = GemHostHandler::new(Arc::new(
            HsmsSettings::new()
                .with_address("127.0.0.1")
                .with_port(port)
                .with_connect_mode(HsmsConnectMode::Passive)
                .with_device_type(DeviceType::Host)
                .with_timeouts(timeouts()),
        ));
        let equipment = GemEquipmentHandler::new(Arc::new(
            HsmsSettings::new()
                .with_address("127.0.0.1")
                .with_port(port)
                .with_connect_mode(HsmsConnectMode::Active)
                .with_device_type(DeviceType::Equipment)
                .with_timeouts(timeouts()),
        ));
        Self { host, equipment }
    }

    fn start(&self) {
        self.host.enable();
        self.equipment.enable();
        assert!(self.host.waitfor_communicating(Some(TIMEOUT)));
        assert!(self.equipment.waitfor_communicating(Some(TIMEOUT)));
    }
}

impl Drop for Pair {
    fn drop(&mut self) {
        self.equipment.disable();
        self.host.disable();
    }
}

fn hcack(reply: &secsgem::secs::StreamFunction) -> Value {
    reply.field("HCACK").expect("HCACK").get()
}

#[test]
fn remote_command_callback_can_talk_to_host() {
    let pair = Pair::new();
    // while the command executes, the equipment sends S1F1 and waits for the host's S1F2;
    // this needs the protocol to keep delivering responses while the callback blocks
    pair.equipment
        .register_remote_command_callback("START", |handler, _| match handler.are_you_there() {
            Ok(Some(_)) => HCACK::ACK,
            _ => HCACK::CANT_PERFORM_NOW,
        });
    pair.start();

    let started = Instant::now();
    let reply = pair.host.send_remote_command("START", Vec::new()).unwrap();
    assert_eq!(hcack(&reply), HCACK::ACK);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn remote_command_waits_for_execution() {
    let pair = Pair::new();
    pair.equipment
        .register_remote_command_callback("START", |_, _| {
            std::thread::sleep(Duration::from_millis(500));
            HCACK::ACK
        });
    pair.equipment
        .register_remote_command_callback("STOP", |_, _| HCACK::CANT_PERFORM_NOW);
    pair.start();

    let started = Instant::now();
    let reply = pair.host.send_remote_command("START", Vec::new()).unwrap();
    assert_eq!(hcack(&reply), HCACK::ACK);
    assert!(started.elapsed() >= Duration::from_millis(500));

    // linktest and other requests are answered while a command executes
    let reply = pair.host.send_remote_command("STOP", Vec::new()).unwrap();
    assert_eq!(hcack(&reply), HCACK::CANT_PERFORM_NOW);
}

/// Wait until a condition is met.
fn wait_until(timeout: Duration, condition: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    condition()
}

#[test]
fn events_triggered_while_host_offline_are_delivered_in_order() {
    let pair = Pair::new();
    for ceid in 61..=63 {
        pair.equipment.add_collection_event(CollectionEvent::new(
            ceid,
            format!("event {ceid}"),
            vec![],
        ));
    }
    let received: Arc<Mutex<Vec<Value>>> = Arc::default();
    {
        let received = received.clone();
        pair.host
            .events()
            .register("collection_event_received", move |data| {
                received
                    .lock()
                    .unwrap()
                    .push(data.get("ceid").cloned().unwrap());
            });
    }
    pair.start();

    let clock = Value::from(&Id::from(StatusVariableId::Clock));
    for ceid in 61..=63 {
        pair.host
            .subscribe_collection_event(ceid, vec![clock.clone()], None)
            .unwrap();
    }

    pair.equipment.trigger_collection_events(vec![Id::from(61)]);
    assert!(wait_until(TIMEOUT, || received.lock().unwrap().len() == 1));

    // the host goes away, events are queued on the equipment
    pair.host.disable();
    assert!(wait_until(TIMEOUT, || !pair
        .equipment
        .is_communicating_now()));
    for ceid in [62, 63, 62] {
        pair.equipment
            .trigger_collection_events(vec![Id::from(ceid)]);
    }
    assert_eq!(pair.equipment.spool_len(), 3);

    // and are delivered in order when it comes back
    pair.host.enable();
    assert!(wait_until(Duration::from_secs(20), || received
        .lock()
        .unwrap()
        .len()
        == 4));
    assert_eq!(
        *received.lock().unwrap(),
        vec![
            Value::from(61),
            Value::from(62),
            Value::from(63),
            Value::from(62)
        ]
    );
    assert!(wait_until(TIMEOUT, || pair.equipment.spool_len() == 0));
}

trait CommunicatingNow {
    fn is_communicating_now(&self) -> bool;
}

impl CommunicatingNow for GemEquipmentHandler {
    fn is_communicating_now(&self) -> bool {
        self.communication_state().current() == secsgem::gem::CommunicationState::Communicating
    }
}

#[test]
fn host_reads_process_programs_and_sets_clock() {
    let dir = std::env::temp_dir().join(format!("secsgem-loopback-pp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("BAKE_180"), "T=180;t=3600").unwrap();

    let pair = Pair::new();
    pair.equipment
        .set_process_program_store(Arc::new(secsgem::gem::DirectoryProcessPrograms::new(&dir)));
    pair.start();

    let list = pair.host.get_process_program_list().unwrap();
    assert_eq!(list, Value::List(vec![Value::from("BAKE_180")]));

    let (ppid, body) = pair.host.request_process_program("BAKE_180").unwrap();
    assert_eq!(ppid, "BAKE_180");
    assert_eq!(body, "T=180;t=3600");
    assert!(pair.host.request_process_program("MISSING").is_err());

    assert_eq!(
        pair.host
            .set_date_time("2031-02-03T04:05:06+00:00")
            .unwrap(),
        0
    );
    let time = pair.host.get_date_time().unwrap();
    let time = secsgem::gem::parse_secs_time(time.as_str().unwrap()).unwrap();
    assert!((time.timestamp() - 1_927_857_906).abs() < 5);
    assert_eq!(pair.host.synchronize_date_time().unwrap(), 0);
    assert!(
        (pair.equipment.clock() - chrono::Local::now())
            .num_seconds()
            .abs()
            < 5
    );

    std::fs::remove_dir_all(&dir).unwrap();
}
