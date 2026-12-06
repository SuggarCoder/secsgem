//! GEM host and equipment talking to each other over HSMS on localhost.

use std::net::TcpListener;
use std::sync::Arc;
use std::time::{Duration, Instant};

use secsgem::common::{DeviceType, Timeouts};
use secsgem::gem::{GemEquipmentHandler, GemHostHandler};
use secsgem::hsms::{HsmsConnectMode, HsmsSettings};
use secsgem::secs::data_items::HCACK;
use secsgem::secs::Value;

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
