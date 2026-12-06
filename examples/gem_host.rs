//! Sample GEM host.
//!
//! Waits for an equipment to connect on 127.0.0.1:5000 (passive HSMS) and offers a few commands
//! on stdin. Run with `RUST_LOG=info cargo run --example gem_host`; communication is logged with
//! the target `secsgem::communication`.

use std::io::BufRead;
use std::sync::Arc;
use std::time::Duration;

use secsgem::common::DeviceType;
use secsgem::gem::GemHostHandler;
use secsgem::hsms::{HsmsConnectMode, HsmsSettings};
use secsgem::secs::Value;

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let settings = HsmsSettings::new()
        .with_address("127.0.0.1")
        .with_port(5000)
        .with_connect_mode(HsmsConnectMode::Passive)
        .with_device_type(DeviceType::Host);

    let host = GemHostHandler::new(Arc::new(settings));
    host.set_mdln("gemhost");
    host.set_softrev("1.0.0");

    host.events().register("collection_event_received", |data| {
        println!(
            "collection event {:?}, report {:?}: {:?}",
            data.get("ceid"),
            data.get("rptid"),
            data.get("values")
        );
    });
    host.events().register("alarm_received", |data| {
        println!(
            "alarm {:?} ({:?}): {:?}",
            data.get("alid"),
            data.get("code"),
            data.get("text")
        );
    });

    host.enable();

    println!("waiting for equipment...");
    if !host.waitfor_communicating(Some(Duration::from_secs(60))) {
        println!("no equipment connected");
    }

    println!(
        "commands: online, offline, svs, sv <id>, ecs, ce <ceid> <dvid>..., rcmd <name>, quit"
    );
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let parts: Vec<&str> = line.split_whitespace().collect();
        let id = |text: &str| {
            text.parse::<i64>()
                .map(Value::from)
                .unwrap_or_else(|_| Value::from(text))
        };

        let result = match parts.as_slice() {
            ["online"] => host.go_online().map(|v| v.to_string()),
            ["offline"] => host.go_offline().map(|v| v.to_string()),
            ["svs"] => host.list_svs(Vec::<Value>::new()).map(|f| f.to_string()),
            ["sv", sv] => host.request_sv(id(sv)).map(|v| v.to_string()),
            ["ecs"] => host.list_ecs(Vec::<Value>::new()).map(|f| f.to_string()),
            ["ce", ceid, dvids @ ..] => host
                .subscribe_collection_event(id(ceid), dvids.iter().map(|d| id(d)).collect(), None)
                .map(|()| "subscribed".to_string()),
            ["rcmd", name] => host
                .send_remote_command(*name, vec![])
                .map(|f| f.to_string()),
            ["quit"] | ["exit"] => break,
            [] => continue,
            _ => Ok("unknown command".to_string()),
        };

        match result {
            Ok(text) => println!("{text}"),
            Err(err) => println!("error: {err}"),
        }
    }

    host.disable();
}
