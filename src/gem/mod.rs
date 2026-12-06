//! GEM (Generic Equipment Model, SEMI E30) handlers.

mod communication_state_machine;
mod control_state_machine;
mod entities;
mod equipment_handler;
mod handler;
mod host_handler;
mod spool;

pub use communication_state_machine::{CommunicationState, CommunicationStateMachine};
pub use control_state_machine::{
    ControlState, ControlStateMachine, InitialControlState, OnlineControlState,
};
pub use entities::{
    Alarm, CollectionEvent, CollectionEventId, CollectionEventLink, CollectionEventReport,
    DataValue, EquipmentConstant, EquipmentConstantId, IdMap, RemoteCommand, RemoteCommandId,
    StatusVariable, StatusVariableId,
};
pub use equipment_handler::{
    DataValueCallback, EquipmentConstantRequestCallback, EquipmentConstantUpdateCallback,
    EquipmentData, GemEquipmentHandler, RemoteCommandCallback, RemoteCommandReply,
    StatusVariableCallback,
};
pub use handler::{CommackCallback, GemHandler};
pub use host_handler::{AlarmCallback, GemHostHandler, TerminalCallback};
pub use spool::DEFAULT_SPOOL_MAX_ENTRIES;
