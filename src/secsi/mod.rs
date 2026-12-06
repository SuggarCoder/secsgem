//! SECS-I (SEMI E4) protocol.

mod header;
mod message;
mod protocol;
#[cfg(feature = "serial")]
mod settings;

pub use header::SecsIHeader;
pub use message::{SecsIBlock, SecsIMessage};
pub use protocol::{SecsIProtocol, ACK, ENQ, EOT, NAK};
#[cfg(feature = "serial")]
pub use settings::SecsISettings;
