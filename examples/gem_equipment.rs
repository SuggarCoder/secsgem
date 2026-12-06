//! Sample GEM equipment.
//!
//! Connects to a host on 127.0.0.1:5000 (active HSMS), provides sample status variables and
//! equipment constants and offers a few commands on stdin. Run with
//! `RUST_LOG=info cargo run --example gem_equipment`.

use std::io::BufRead;
use std::sync::{Arc, Mutex};

use secsgem::common::DeviceType;
use secsgem::gem::{Alarm, EquipmentConstant, GemEquipmentHandler, StatusVariable};
use secsgem::hsms::{HsmsConnectMode, HsmsSettings};
use secsgem::secs::data_items::{ALCD, HCACK};
use secsgem::secs::{Id, Value, VarType};

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let settings = HsmsSettings::new()
        .with_address("127.0.0.1")
        .with_port(5000)
        .with_connect_mode(HsmsConnectMode::Active)
        .with_device_type(DeviceType::Equipment);

    let equipment = GemEquipmentHandler::new(Arc::new(settings));
    equipment.set_mdln("gemequp");
    equipment.set_softrev("1.0.0");

    // values provided by the "machine"
    let sv1 = Arc::new(Mutex::new(Value::from(123)));
    let sv2 = Arc::new(Mutex::new(Value::from("sample sv")));
    let ec1 = Arc::new(Mutex::new(Value::from(321)));
    let ec2 = Arc::new(Mutex::new(Value::from("sample ec")));

    equipment.add_status_variable(StatusVariable::new(
        10,
        "sample1, numeric SVID, U4",
        "meters",
        VarType::U4,
        true,
    ));
    equipment.add_status_variable(StatusVariable::new(
        "SV2",
        "sample2, text SVID, String",
        "chars",
        VarType::String,
        true,
    ));
    equipment.add_equipment_constant(EquipmentConstant::new(
        20,
        "sample1, numeric ECID, U4",
        0,
        500,
        50,
        "degrees",
        VarType::U4,
        true,
    ));
    equipment.add_equipment_constant(EquipmentConstant::new(
        "EC2",
        "sample2, text ECID, String",
        Value::None,
        Value::None,
        "",
        "chars",
        VarType::String,
        true,
    ));
    equipment.add_alarm(Alarm::new(
        100,
        "sample alarm",
        "sample alarm text",
        ALCD::PERSONAL_SAFETY,
        1,
        1,
    ));

    {
        let (sv1, sv2) = (sv1.clone(), sv2.clone());
        equipment.set_status_variable_callback(move |_, svid, sv| {
            let value = if *svid == Id::from(10) {
                sv1.lock().unwrap().clone()
            } else if *svid == Id::from("SV2") {
                sv2.lock().unwrap().clone()
            } else {
                sv.value.clone()
            };
            sv.value_type.with(value)
        });
    }
    {
        let (ec1, ec2) = (ec1.clone(), ec2.clone());
        equipment.set_equipment_constant_request_callback(move |_, ecid, ec| {
            let value = if *ecid == Id::from(20) {
                ec1.lock().unwrap().clone()
            } else if *ecid == Id::from("EC2") {
                ec2.lock().unwrap().clone()
            } else {
                ec.value.clone()
            };
            ec.value_type.with(value)
        });
    }
    {
        let (ec1, ec2) = (ec1.clone(), ec2.clone());
        equipment.set_equipment_constant_update_callback(move |_, ecid, _, value| {
            if *ecid == Id::from(20) {
                *ec1.lock().unwrap() = value.clone();
            } else if *ecid == Id::from("EC2") {
                *ec2.lock().unwrap() = value.clone();
            }
        });
    }
    // the callback runs the command and returns the HCACK sent to the host in S2F42
    equipment.register_remote_command_callback("START", |_, _| {
        println!("START received");
        HCACK::ACK
    });
    equipment.register_remote_command_callback("STOP", |_, _| {
        println!("STOP received");
        HCACK::ACK
    });

    equipment.enable();

    println!("commands: sv1 <value>, alarm set|clear, local, remote, offline, online, quit");
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let parts: Vec<&str> = line.split_whitespace().collect();

        let result = match parts.as_slice() {
            ["sv1", value] => {
                *sv1.lock().unwrap() = value
                    .parse::<i64>()
                    .map(Value::from)
                    .unwrap_or(Value::from(0));
                Ok(())
            }
            ["alarm", "set"] => equipment.set_alarm(100),
            ["alarm", "clear"] => equipment.clear_alarm(100),
            ["local"] => equipment.control_switch_online_local(),
            ["remote"] => equipment.control_switch_online_remote(),
            ["offline"] => equipment.control_switch_offline(),
            ["online"] => equipment.control_switch_online(),
            ["quit"] | ["exit"] => break,
            [] => continue,
            _ => {
                println!("unknown command");
                Ok(())
            }
        };

        match result {
            Ok(()) => println!(
                "control state: {}",
                equipment.control_state().current_name()
            ),
            Err(err) => println!("error: {err}"),
        }
    }

    equipment.disable();
}
