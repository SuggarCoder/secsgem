//! GEM host checking an oven equipment, used for the interoperability test with the Python
//! secsgem equipment (`interop/oven_equipment.py`). Exits with code 1 if a check failed.
//!
//! ```bash
//! cargo run --example oven_host -- --port 5000
//! ```

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use secsgem::common::DeviceType;
use secsgem::gem::GemHostHandler;
use secsgem::hsms::{HsmsConnectMode, HsmsSettings};
use secsgem::secs::{StreamFunction, Value};

const TIMEOUT: Duration = Duration::from_secs(20);

struct Checks {
    failures: Vec<String>,
}

impl Checks {
    fn check(&mut self, name: &str, condition: bool, detail: impl std::fmt::Debug) {
        if condition {
            println!("PASS {name}");
        } else {
            println!("FAIL {name} {detail:?}");
            self.failures.push(name.to_string());
        }
    }
}

fn field(function: &StreamFunction, name: &str) -> Value {
    function.field(name).map(|v| v.get()).unwrap_or(Value::None)
}

fn main() {
    env_logger::init();
    let mut port = 5000u16;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--port" {
            port = args
                .next()
                .and_then(|p| p.parse().ok())
                .expect("invalid port");
        }
    }

    let host = GemHostHandler::new(Arc::new(
        HsmsSettings::new()
            .with_address("127.0.0.1")
            .with_port(port)
            .with_connect_mode(HsmsConnectMode::Passive)
            .with_device_type(DeviceType::Host),
    ));

    let (event_tx, events) = mpsc::channel::<(Value, Vec<Value>)>();
    let event_tx = Mutex::new(event_tx);
    host.events()
        .register("collection_event_received", move |data| {
            let ceid = data.get("ceid").cloned().unwrap_or_default();
            let values = match data.get("values") {
                Some(Value::List(values)) => values
                    .iter()
                    .map(|v| match v {
                        Value::Dict(fields) => fields
                            .iter()
                            .find(|(k, _)| k == "value")
                            .map(|(_, v)| v.clone())
                            .unwrap_or_default(),
                        other => other.clone(),
                    })
                    .collect(),
                _ => Vec::new(),
            };
            let _ = event_tx.lock().unwrap().send((ceid, values));
        });
    let (alarm_tx, alarms) = mpsc::channel::<(Value, Value, Value)>();
    let alarm_tx = Mutex::new(alarm_tx);
    host.set_alarm_callback(move |_, alid, alcd, altx| {
        let _ = alarm_tx
            .lock()
            .unwrap()
            .send((alid.clone(), alcd.clone(), altx.clone()));
        0
    });

    host.enable();
    let mut checks = Checks {
        failures: Vec::new(),
    };
    if let Err(err) = run(&host, &mut checks, &events, &alarms) {
        checks.check("no library error", false, err);
    }
    host.disable();

    println!("{} failures", checks.failures.len());
    std::process::exit(i32::from(!checks.failures.is_empty()));
}

fn wait_events(
    events: &mpsc::Receiver<(Value, Vec<Value>)>,
    count: usize,
) -> Vec<(Value, Vec<Value>)> {
    let deadline = Instant::now() + TIMEOUT;
    let mut received = Vec::new();
    while received.len() < count {
        let left = deadline.saturating_duration_since(Instant::now());
        match events.recv_timeout(left) {
            Ok(event) => received.push(event),
            Err(_) => break,
        }
    }
    received
}

fn run(
    host: &GemHostHandler,
    checks: &mut Checks,
    events: &mpsc::Receiver<(Value, Vec<Value>)>,
    alarms: &mpsc::Receiver<(Value, Value, Value)>,
) -> secsgem::Result<()> {
    checks.check(
        "communication established",
        host.waitfor_communicating(Some(TIMEOUT)),
        (),
    );

    // S1F1
    let s1f2 = host.decode(host.are_you_there()?.as_ref())?;
    checks.check(
        "S1F1 are you there",
        s1f2.get() == Value::List(vec!["pyoven".into(), "0.2.0".into()]),
        s1f2.get(),
    );

    // status variables
    let svs = host.list_svs(Vec::<Value>::new())?;
    let names: Vec<(Value, Value)> = svs
        .children()
        .map(|sv| {
            (
                sv.field("SVID").map(|v| v.get()).unwrap_or_default(),
                sv.field("SVNAME").map(|v| v.get()).unwrap_or_default(),
            )
        })
        .collect();
    checks.check(
        "S1F11 status variable list",
        names.contains(&(Value::from(100), Value::from("OvenTemperature"))),
        &names,
    );
    let values = host.request_svs(secsgem::vlist![100, 101])?.get();
    let ok = matches!(&values, Value::List(v) if v.len() == 2
        && v[0].as_float().is_some_and(|t| (t - 25.0).abs() < 0.01)
        && v[1] == "IDLE");
    checks.check("S1F3 status variables", ok, &values);

    // equipment constants
    checks.check(
        "S2F15 set equipment constant",
        host.set_ec(200, 300)? == 0,
        (),
    );
    checks.check(
        "S2F15 out of range denied",
        host.set_ec(200, 1000)? != 0,
        (),
    );
    let ec = host.request_ec(200)?.get();
    checks.check(
        "S2F13 equipment constant",
        ec == Value::List(vec![Value::from(300)]),
        &ec,
    );

    // reports
    host.subscribe_collection_event(300, vec![Value::from(400)], None)?;
    host.subscribe_collection_event(301, vec![Value::from(401)], None)?;
    host.subscribe_collection_event(501, vec![Value::from(101)], None)?;

    // remote command (the Python library acknowledges with HCACK 4 before executing)
    let reply = host.send_remote_command(
        "BAKE",
        vec![
            (Value::from("RECIPE"), Value::from("BAKE_180")),
            (Value::from("TEMP"), Value::from("180")),
        ],
    )?;
    checks.check(
        "S2F41 BAKE",
        field(&reply, "HCACK") == 4,
        field(&reply, "HCACK"),
    );
    let received = wait_events(events, 1);
    checks.check(
        "S6F11 BakeStarted with report",
        received.first().is_some_and(|(ceid, values)| {
            *ceid == 300 && values.first().is_some_and(|v| *v == "BAKE_180")
        }),
        &received,
    );
    let state = host.request_svs(secsgem::vlist![101])?.get();
    checks.check(
        "oven running",
        state == Value::List(vec![Value::from("RUNNING")]),
        &state,
    );

    // alarms
    host.enable_alarm(500)?;
    let reply = host.send_remote_command("ALARM", Vec::new())?;
    checks.check(
        "S2F41 ALARM",
        field(&reply, "HCACK") == 4,
        field(&reply, "HCACK"),
    );
    match alarms.recv_timeout(TIMEOUT) {
        Ok((alid, alcd, altx)) => checks.check(
            "S5F1 alarm report",
            alid == 500
                && alcd.as_int().is_some_and(|c| c & 0x80 != 0)
                && altx == "oven over temperature",
            (alid, alcd, altx),
        ),
        Err(_) => checks.check("S5F1 alarm report", false, "no alarm"),
    }
    let received = wait_events(events, 1);
    checks.check(
        "S6F11 alarm event",
        received.first().is_some_and(|(ceid, _)| *ceid == 501),
        &received,
    );

    // event order
    let reply =
        host.send_remote_command("BURST", vec![(Value::from("COUNT"), Value::from("20"))])?;
    checks.check(
        "S2F41 BURST",
        field(&reply, "HCACK") == 4,
        field(&reply, "HCACK"),
    );
    let received = wait_events(events, 20);
    let sequence: Vec<Value> = received
        .iter()
        .filter(|(ceid, _)| *ceid == 301)
        .filter_map(|(_, values)| values.first().cloned())
        .collect();
    checks.check(
        "S6F11 events in order",
        sequence == (0..20).map(Value::from).collect::<Vec<_>>(),
        &sequence,
    );

    // online / offline
    checks.check("S1F15 go offline", host.go_offline()? == 0, ());
    checks.check("S1F17 go online", host.go_online()? == 0, ());
    Ok(())
}
