# secsgem (Rust port)

SECS/GEM implementation in Rust (HSMS, SECS-I, SECS-II, GEM).

[![Tests](https://github.com/SuggarCoder/secsgem/actions/workflows/build.yaml/badge.svg)](https://github.com/SuggarCoder/secsgem/actions/workflows/build.yaml)

> **This is a port.** This repository is a fork of the Python library
> [bparzella/secsgem](https://github.com/bparzella/secsgem), ported to Rust. Version 0.3.0 keeps the
> structure of the Python package: the modules `common`, `hsms`, `secsi`, `secsitcp`, `secs` and
> `gem` correspond to the Python subpackages. On top of the port, the equipment side has additions
> for production use (synchronous remote commands, ordered and spooled event delivery, process
> programs, time set, persistent host configuration), see [below](#equipment-features).
> Issues with this port belong to this fork, not to the original project.

The CI runs the unit and integration tests on Linux, macOS and Windows (stable and the minimum
supported Rust version), an [interoperability test](#interoperability-with-the-python-library)
against the original Python library, and a static RISC-V 64 build tested in qemu.

## Features

* **SECS-II** (SEMI E5) message layer: variables (`L`, `B`, `BOOLEAN`, `A`, `J`, `I1`-`I8`, `U1`-`U8`, `F4`, `F8`),
  data items and streams/functions generated from `data/data_items.yaml` and `data/functions.yaml`, SFDL parser
* **HSMS** (SEMI E37) over TCP/IP, active and passive
* **SECS-I** (SEMI E4) over a serial port (`serial` feature, enabled by default) and over TCP/IP
* **GEM** (SEMI E30) host and equipment handlers: communication and control state models, status variables,
  data values, equipment constants, collection events and reports, alarms, remote commands, clock,
  process programs (stream 7), spooling (S6F23)
* static builds for embedded Linux, e.g. RISC-V 64 with musl (see [Cross compiling](#cross-compiling))

## Installation

Add the crate to your `Cargo.toml`:

```toml
[dependencies]
secsgem = { git = "https://github.com/SuggarCoder/secsgem" }
```

To build without serial port support, disable the default features:

```toml
secsgem = { git = "https://github.com/SuggarCoder/secsgem", default-features = false }
```

The minimum supported Rust version is 1.85.

## Sample

```rust,no_run
use std::sync::Arc;
use std::time::Duration;

use secsgem::common::DeviceType;
use secsgem::gem::GemHostHandler;
use secsgem::hsms::{HsmsConnectMode, HsmsSettings};

fn main() -> secsgem::Result<()> {
    env_logger::init();

    let settings = HsmsSettings::new()
        .with_address("127.0.0.1")
        .with_port(5000)
        .with_connect_mode(HsmsConnectMode::Passive)
        .with_device_type(DeviceType::Host);

    let host = GemHostHandler::new(Arc::new(settings));
    host.set_mdln("gemhost");
    host.set_softrev("1.0.0");

    host.events().register("collection_event_received", |data| {
        println!("collection event {:?}: {:?}", data.get("ceid"), data.get("values"));
    });

    host.enable();

    if host.waitfor_communicating(Some(Duration::from_secs(30))) {
        println!("{}", host.list_svs(Vec::<secsgem::secs::Value>::new())?);
    }

    host.disable();
    Ok(())
}
```

More complete samples are in [`examples/`](examples):

```bash
cargo run --example gem_host
```

```bash
cargo run --example gem_equipment
```

[`examples/oven_equipment.rs`](examples/oven_equipment.rs) is a simulated bake oven using all equipment
features below, [`examples/oven_host.rs`](examples/oven_host.rs) a host that checks such an oven.

### Equipment

```rust,no_run
use std::sync::Arc;

use secsgem::common::DeviceType;
use secsgem::gem::{GemEquipmentHandler, StatusVariable};
use secsgem::hsms::{HsmsConnectMode, HsmsSettings};
use secsgem::secs::data_items::HCACK;
use secsgem::secs::VarType;

let settings = HsmsSettings::new()
    .with_connect_mode(HsmsConnectMode::Active)
    .with_device_type(DeviceType::Equipment);

let equipment = GemEquipmentHandler::new(Arc::new(settings));
equipment.add_status_variable(StatusVariable::new(10, "Temperature", "degC", VarType::U4, true));
equipment.set_status_variable_callback(|_, _svid, sv| sv.value_type.with(42));
// the command runs in the callback, its result is sent to the host as S2F42
equipment.register_remote_command_callback("START", |_, params| {
    println!("START {params:?}");
    HCACK::ACK
});
equipment.enable();
```

### Working with SECS-II data

```rust
use secsgem::secs::functions::SecsS01F03;
use secsgem::secs::data_items::MDLN;
use secsgem::vlist;

let mdln = MDLN::with("secsgem").unwrap();
assert_eq!(mdln.to_string(), "<A \"secsgem\">");

let s1f3 = SecsS01F03::with(vlist![1, "SV2"]).unwrap();
let encoded = s1f3.encode().unwrap();
assert_eq!(encoded[0], 0x01); // list header
```

## Equipment features

These are additions of this fork, the Python library doesn't have them.

### Remote commands (S2F41) are answered after execution

The callback of a remote command runs before S2F42 is sent and returns the `HCACK`. A command
that is acknowledged with `HCACK::ACK` triggers its "finished" collection event after the reply.
The callback runs on a separate message handler thread, so it may take time (within the host's
T3 timeout) and may itself send messages to the host.

```rust,ignore
equipment.register_remote_command_callback("BAKE", |handler, params| {
    // validate, start the oven and wait for the confirmation ...
    if !start_oven(params) {
        return RemoteCommandReply::new(HCACK::CANT_PERFORM_NOW);
    }
    RemoteCommandReply::new(HCACK::ACK) // or with_parameter_error("TEMP", CPACK::CPVAL_ILLEGAL_VALUE)
});
```

Commands without a callback (including `START` and `STOP`) are denied with `HCACK::INVALID_COMMAND`.

### Events and alarms are delivered in order

Collection event reports (S6F11) and alarm reports (S5F1) are put into one send queue. The report
data is collected when the event is triggered. Messages are sent one at a time in the order they
were triggered, a message stays queued until the host replied. While the host is not connected
(or doesn't reply within T3), messages are kept and sent in the original order once communication
is established again.

```rust,ignore
// keep the queue in a file, so queued events survive a restart (power loss)
equipment.enable_spool("/var/lib/oven/spool.bin")?;
equipment.set_spool_max_entries(10_000); // oldest messages are dropped when full
// default: queued messages are sent automatically after reconnect; with false they are held
// until the host requests them with S6F23 (transmit or purge)
equipment.set_spool_auto_transmit(false);
```

### Process programs (stream 7)

S7F19 (list), S7F5 (request), S7F1/S7F3 (load inquire/send) and S7F17 (delete) are answered from a
`ProcessProgramStore`. `DirectoryProcessPrograms` keeps one file per recipe in a directory.

```rust,ignore
equipment.set_process_program_store(Arc::new(
    DirectoryProcessPrograms::new("/var/lib/oven/recipes").writable(true),
));
```

### Date and time (S2F31, S2F17)

S2F17 answers the equipment clock. S2F31 calls the time set callback (e.g. to set the system clock);
without a callback, an offset to the system clock is kept and used for the equipment clock.

```rust,ignore
equipment.set_time_set_callback(|_, time| set_system_clock(time));
```

### Persistent host configuration

Report definitions (S2F33), event links (S2F35), event enable states (S2F37), alarm enable states
(S5F3) and equipment constant values (S2F15) are saved to a JSON file when they change and restored
at start, so the host doesn't need to configure the equipment again after a restart.

```rust,ignore
// after adding the variables, events and alarms, before enable()
equipment.enable_persistence("/var/lib/oven/gem_state.json")?;
```

## Logging

The library logs through the [`log`](https://crates.io/crates/log) crate. Useful targets:

* `secsgem::communication` - decoded messages sent and received
* `secsgem::bytestream` - raw bytes sent and received
* `secsgem::connection`, `secsgem::state_machine` - connection handling and state changes

## Interoperability with the Python library

[`interop/run.sh`](interop/run.sh) tests this port against the original Python library (taken from
the repository history) in both directions:

1. Python host ([`interop/oven_host.py`](interop/oven_host.py)) against the Rust oven equipment
2. Rust host ([`examples/oven_host.rs`](examples/oven_host.rs)) against a Python oven equipment
   ([`interop/oven_equipment.py`](interop/oven_equipment.py))

They cover S1F1/F3/F11/F13/F15/F17, S2F13/F15/F17/F29/F33/F35/F37/F41, S5F1/F3, S6F11 (including
order of 20 events in a burst), S7F3/F5/F19. The test needs git history, cargo and python3:

```bash
interop/run.sh
```

## Cross compiling

Static binaries for RISC-V 64 Linux (e.g. boards with an Allwinner D1/D213) are linked with the
LLVM linker shipped with Rust, no C cross toolchain is needed (see [`.cargo/config.toml`](.cargo/config.toml)):

```bash
rustup target add riscv64gc-unknown-linux-musl
```

```bash
cargo build --release --target riscv64gc-unknown-linux-musl --example oven_equipment
```

The binary is `target/riscv64gc-unknown-linux-musl/release/examples/oven_equipment` (about 2 MB,
statically linked, no dependencies on the board). The CI builds it (artifact
`secsgem-examples-riscv64gc-unknown-linux-musl`) and runs the interoperability test with it in qemu.

### Memory

[`interop/measure_memory.sh`](interop/measure_memory.sh) prints the resident memory of a running process
(only needs a POSIX shell and `/proc`, so it runs on the board):

```bash
./oven_equipment --passive --port 5000 --programs ./recipes --seconds 600 &
./measure_memory.sh $! 120
```

Measured on x86_64 Linux after the complete interoperability test (static musl build, 4 threads):

| Equipment | VmRSS | anonymous memory |
|---|---|---|
| Rust `oven_equipment` | 2.1 MB | 0.35 MB |
| Python 3.13 `interop/oven_equipment.py` | 24 MB | 14 MB |

Numbers on the target board still need to be measured there; under qemu user emulation the
emulator itself is included in the RSS and the numbers don't mean anything.

## Development

```bash
cargo test
```

```bash
cargo clippy --all-targets
```

The data item and stream/function definitions are maintained in `data/*.yaml`; the Rust code for them is
generated by `build.rs` at compile time.

## Contribute

Issues and pull requests for the Rust port: [SuggarCoder/secsgem](https://github.com/SuggarCoder/secsgem).
The original Python library is maintained at [bparzella/secsgem](https://github.com/bparzella/secsgem).
