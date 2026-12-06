//! Simulated bake oven as GEM equipment.
//!
//! Used for the interoperability test with the Python secsgem host (`interop/oven_host.py`) and
//! as a sample for an oven controller:
//!
//! * status variables: 100 oven temperature (F4), 101 oven state (A)
//! * data values: 400 recipe of the bake (A), 401 sequence number (U4)
//! * equipment constant: 200 maximum temperature (U4, 0-400, default 250)
//! * collection events: 300 bake started, 301 sequence event, 302 bake stopped, 501/502 alarm
//!   set/cleared
//! * alarm: 500 over temperature
//! * remote commands: `BAKE` (RECIPE, TEMP) is acknowledged after the oven started, `STOP`,
//!   `ALARM` / `CLEAR` set and clear alarm 500, `BURST` (COUNT) triggers event 301 COUNT times
//! * process programs: files in the `--programs` directory
//!
//! ```bash
//! cargo run --example oven_equipment -- --port 5000 --programs /tmp/recipes
//! ```
//!
//! Options: `--address A`, `--port P`, `--passive` (default active), `--programs DIR`,
//! `--state FILE` (persist host configuration), `--spool FILE` (persist queued events),
//! `--seconds N` (exit after N seconds, default: run until stdin is closed).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use secsgem::common::DeviceType;
use secsgem::gem::{
    Alarm, CollectionEvent, DataValue, DirectoryProcessPrograms, EquipmentConstant,
    GemEquipmentHandler, ProcessProgramStore, RemoteCommand, RemoteCommandReply, StatusVariable,
};
use secsgem::hsms::{HsmsConnectMode, HsmsSettings};
use secsgem::secs::data_items::{ALCD, CPACK, HCACK};
use secsgem::secs::{Id, Value, VarType};

#[derive(Debug)]
struct Oven {
    temperature: f64,
    state: &'static str,
    recipe: String,
}

struct Options {
    address: String,
    port: u16,
    passive: bool,
    programs: Option<String>,
    state: Option<String>,
    spool: Option<String>,
    seconds: Option<u64>,
}

fn options() -> Options {
    let mut options = Options {
        address: "127.0.0.1".to_string(),
        port: 5000,
        passive: false,
        programs: None,
        state: None,
        spool: None,
        seconds: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().expect("missing option value");
        match arg.as_str() {
            "--address" => options.address = value(),
            "--port" => options.port = value().parse().expect("invalid port"),
            "--passive" => options.passive = true,
            "--programs" => options.programs = Some(value()),
            "--state" => options.state = Some(value()),
            "--spool" => options.spool = Some(value()),
            "--seconds" => options.seconds = Some(value().parse().expect("invalid seconds")),
            other => panic!("unknown option {other}"),
        }
    }
    options
}

/// Value of a remote command parameter as number (CPVAL may be text or numeric).
fn number(value: &Value) -> Option<f64> {
    value
        .as_float()
        .or_else(|| value.as_str().and_then(|s| s.trim().parse().ok()))
}

fn text(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| value.to_string())
}

fn main() -> secsgem::Result<()> {
    env_logger::init();
    let options = options();

    let settings = HsmsSettings::new()
        .with_address(options.address.as_str())
        .with_port(options.port)
        .with_connect_mode(if options.passive {
            HsmsConnectMode::Passive
        } else {
            HsmsConnectMode::Active
        })
        .with_device_type(DeviceType::Equipment);
    let equipment = GemEquipmentHandler::new(Arc::new(settings));
    equipment.set_mdln("oven");
    equipment.set_softrev("1.0.0");

    let oven = Arc::new(Mutex::new(Oven {
        temperature: 25.0,
        state: "IDLE",
        recipe: String::new(),
    }));

    // variables
    equipment.add_status_variable(StatusVariable::new(
        100,
        "OvenTemperature",
        "degC",
        VarType::F4,
        true,
    ));
    equipment.add_status_variable(StatusVariable::new(
        101,
        "OvenState",
        "",
        VarType::String,
        true,
    ));
    equipment.add_data_value(DataValue::new(400, "BakeRecipe", VarType::String, false));
    equipment.add_data_value(DataValue::new(401, "Sequence", VarType::U4, false));
    equipment.add_equipment_constant(EquipmentConstant::new(
        200,
        "MaxTemperature",
        0,
        400,
        250,
        "degC",
        VarType::U4,
        false,
    ));
    {
        let oven = oven.clone();
        equipment.set_status_variable_callback(move |_, svid, sv| {
            let oven = oven.lock().expect("oven lock");
            match svid {
                Id::Int(100) => sv.value_type.with(oven.temperature),
                Id::Int(101) => sv.value_type.with(oven.state),
                _ => sv.value_type.with(sv.value.clone()),
            }
        });
    }

    // events and alarms
    equipment.add_collection_event(CollectionEvent::new(
        300,
        "BakeStarted",
        vec![Id::from(400)],
    ));
    equipment.add_collection_event(CollectionEvent::new(
        301,
        "SequenceEvent",
        vec![Id::from(401)],
    ));
    equipment.add_collection_event(CollectionEvent::new(302, "BakeStopped", vec![]));
    equipment.add_collection_event(CollectionEvent::new(501, "OverTemperatureSet", vec![]));
    equipment.add_collection_event(CollectionEvent::new(502, "OverTemperatureCleared", vec![]));
    equipment.add_alarm(Alarm::new(
        500,
        "OverTemperature",
        "oven over temperature",
        ALCD::EQUIPMENT_SAFETY,
        501,
        502,
    ));

    // remote commands
    equipment.add_remote_command(RemoteCommand::new(
        "BAKE",
        "start baking",
        vec!["RECIPE".to_string(), "TEMP".to_string()],
        300,
    ));
    equipment.add_remote_command(RemoteCommand::new("ALARM", "set alarm", vec![], 501));
    equipment.add_remote_command(RemoteCommand::new("CLEAR", "clear alarm", vec![], 502));
    equipment.add_remote_command(RemoteCommand::new(
        "BURST",
        "trigger events",
        vec!["COUNT".to_string()],
        302,
    ));

    let programs: Option<Arc<DirectoryProcessPrograms>> = options
        .programs
        .as_ref()
        .map(|dir| Arc::new(DirectoryProcessPrograms::new(dir).writable(true)));
    if let Some(programs) = &programs {
        equipment.set_process_program_store(programs.clone());
    }

    {
        let oven = oven.clone();
        let programs = programs.clone();
        equipment.register_remote_command_callback("BAKE", move |handler, params| {
            let param = |name: &str| {
                params
                    .iter()
                    .find(|(n, _)| n == name)
                    .map(|(_, v)| v.clone())
            };
            let recipe = param("RECIPE").map(|v| text(&v)).unwrap_or_default();
            let max = handler
                .data()
                .equipment_constants
                .get(&Id::from(200))
                .and_then(|ec| number(&ec.value))
                .unwrap_or(250.0);

            let mut reply = RemoteCommandReply::new(HCACK::ACK);
            match param("TEMP").as_ref().and_then(number) {
                Some(temp) if temp <= max => {}
                _ => {
                    reply = RemoteCommandReply::new(HCACK::PARAMETER_INVALID)
                        .with_parameter_error("TEMP", CPACK::CPVAL_ILLEGAL_VALUE)
                }
            }
            if let Some(programs) = &programs {
                if programs.get(&recipe).is_none() {
                    reply = RemoteCommandReply::new(HCACK::PARAMETER_INVALID)
                        .with_parameter_error("RECIPE", CPACK::CPVAL_ILLEGAL_VALUE);
                }
            }
            if reply.hcack != HCACK::ACK {
                return reply;
            }

            // start the oven and wait until it confirmed (simulated)
            std::thread::sleep(Duration::from_millis(200));
            {
                let mut oven = oven.lock().expect("oven lock");
                oven.state = "RUNNING";
                oven.recipe = recipe.clone();
                oven.temperature = 30.0;
            }
            if let Some(dv) = handler.data().data_values.get_mut(&Id::from(400)) {
                dv.value = Value::from(recipe.as_str());
            }
            // HCACK 0: the BakeStarted event (300) follows S2F42
            reply
        });
    }
    {
        let oven = oven.clone();
        equipment.register_remote_command_callback("STOP", move |handler, _| {
            oven.lock().expect("oven lock").state = "IDLE";
            handler.trigger_collection_events(vec![Id::from(302)]);
            HCACK::ACK
        });
    }
    equipment.register_remote_command_callback("ALARM", |handler, _| {
        match handler.set_alarm(500) {
            Ok(()) => HCACK::ACK_FINISH_LATER,
            Err(_) => HCACK::CANT_PERFORM_NOW,
        }
    });
    equipment.register_remote_command_callback("CLEAR", |handler, _| {
        match handler.clear_alarm(500) {
            Ok(()) => HCACK::ACK_FINISH_LATER,
            Err(_) => HCACK::CANT_PERFORM_NOW,
        }
    });
    equipment.register_remote_command_callback("BURST", |handler, params| {
        let count = params
            .iter()
            .find(|(name, _)| name == "COUNT")
            .and_then(|(_, v)| number(v))
            .unwrap_or(10.0) as u32;
        for sequence in 0..count {
            if let Some(dv) = handler.data().data_values.get_mut(&Id::from(401)) {
                dv.value = Value::from(sequence);
            }
            handler.trigger_collection_events(vec![Id::from(301)]);
        }
        HCACK::ACK
    });

    if let Some(state) = &options.state {
        equipment.enable_persistence(state)?;
    }
    if let Some(spool) = &options.spool {
        equipment.enable_spool(spool)?;
    }

    equipment.enable();
    println!(
        "oven equipment running on {}:{}",
        options.address, options.port
    );

    match options.seconds {
        Some(seconds) => std::thread::sleep(Duration::from_secs(seconds)),
        None => {
            // run until stdin is closed
            let mut line = String::new();
            while std::io::stdin()
                .read_line(&mut line)
                .map(|n| n > 0)
                .unwrap_or(false)
            {
                line.clear();
            }
        }
    }

    equipment.disable();
    Ok(())
}
