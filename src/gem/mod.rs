//! GEM (Generic Equipment Model, SEMI E30) handlers.

mod communication_state_machine;
mod control_state_machine;
mod entities;
mod equipment_handler;
mod handler;
mod host_handler;
mod persistence;
mod process_programs;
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
    parse_secs_time, DataValueCallback, EquipmentConstantRequestCallback,
    EquipmentConstantUpdateCallback, EquipmentData, GemEquipmentHandler, RemoteCommandCallback,
    RemoteCommandReply, StatusVariableCallback, TimeSetCallback,
};
pub use handler::{CommackCallback, GemHandler};
pub use host_handler::{AlarmCallback, GemHostHandler, TerminalCallback};
pub use process_programs::{DirectoryProcessPrograms, ProcessProgramStore};
pub use spool::DEFAULT_SPOOL_MAX_ENTRIES;
