//! Common infrastructure shared by the protocol and message layers.

pub mod block_send_info;
pub mod byte_queue;
pub mod codec_jis_x_0201;
pub mod connection;
pub mod events;
pub mod helpers;
pub mod message;
pub mod protocol;
#[cfg(feature = "serial")]
pub mod serial_connection;
pub mod settings;
pub mod state_machine;
pub mod tcp_connection;
pub mod timeouts;
pub mod timer;
pub(crate) mod worker;

pub use block_send_info::{BlockSendInfo, BlockSendResult};
pub use byte_queue::ByteQueue;
pub use connection::{Connection, ConnectionEvents};
pub use events::{CallbackId, Callbacks, Event, EventData, EventProducer, EventTarget};
pub use helpers::{format_hex, indent_block, indent_line, is_windows};
pub use message::{GenericHeader, Header, Message};
pub use protocol::{Protocol, ProtocolCore, ProtocolDispatcher, COMMUNICATION_LOG};
#[cfg(feature = "serial")]
pub use serial_connection::SerialConnection;
pub use settings::{CommonSettings, DeviceType, Settings};
pub use state_machine::{State, StateMachine, Transition};
pub use tcp_connection::{TcpConnection, TcpEndpoint, TcpMode};
pub use timeouts::Timeouts;
pub use timer::Timer;
