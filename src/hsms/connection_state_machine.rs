//! HSMS connection state machine.

use std::fmt;
use std::ops::Deref;

use crate::common::{State, StateMachine, Transition};
use crate::Result;

/// States of the HSMS connection state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConnectionState {
    /// No TCP connection
    NotConnected,
    /// TCP connection established (parent state)
    Connected,
    /// Connected but not selected
    ConnectedNotSelected,
    /// Connected and selected
    ConnectedSelected,
}

/// HSMS connection state machine.
///
/// ```
/// use secsgem::hsms::{ConnectionState, ConnectionStateMachine};
///
/// let csm = ConnectionStateMachine::new();
/// assert_eq!(csm.current(), ConnectionState::NotConnected);
/// csm.connect().unwrap();
/// assert_eq!(csm.current(), ConnectionState::ConnectedNotSelected);
/// assert!(csm.select().is_ok());
/// assert!(csm.select().is_err());
/// ```
pub struct ConnectionStateMachine {
    machine: StateMachine<ConnectionState>,
}

impl Default for ConnectionStateMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for ConnectionStateMachine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.machine.fmt(f)
    }
}

impl Deref for ConnectionStateMachine {
    type Target = StateMachine<ConnectionState>;

    fn deref(&self) -> &Self::Target {
        &self.machine
    }
}

impl ConnectionStateMachine {
    /// Create the state machine in state NOT_CONNECTED.
    pub fn new() -> Self {
        use ConnectionState::*;

        let states = vec![
            State {
                state: NotConnected,
                name: "NOT_CONNECTED",
                parent: None,
            },
            State {
                state: Connected,
                name: "CONNECTED",
                parent: None,
            },
            State {
                state: ConnectedNotSelected,
                name: "CONNECTED_NOT_SELECTED",
                parent: Some(Connected),
            },
            State {
                state: ConnectedSelected,
                name: "CONNECTED_SELECTED",
                parent: Some(Connected),
            },
        ];

        let transitions = vec![
            Transition {
                name: "connect",
                sources: vec![NotConnected],
                destination: ConnectedNotSelected,
            },
            Transition {
                name: "disconnect",
                sources: vec![ConnectedNotSelected, ConnectedSelected],
                destination: NotConnected,
            },
            Transition {
                name: "select",
                sources: vec![ConnectedNotSelected],
                destination: ConnectedSelected,
            },
            Transition {
                name: "deselect",
                sources: vec![ConnectedSelected],
                destination: ConnectedNotSelected,
            },
            Transition {
                name: "timeoutT7",
                sources: vec![ConnectedNotSelected],
                destination: NotConnected,
            },
        ];

        Self {
            machine: StateMachine::new("ConnectionStateMachine", states, transitions, NotConnected),
        }
    }

    /// Perform the connect transition.
    pub fn connect(&self) -> Result<()> {
        self.machine.perform_transition("connect")
    }

    /// Perform the disconnect transition.
    pub fn disconnect(&self) -> Result<()> {
        self.machine.perform_transition("disconnect")
    }

    /// Perform the select transition.
    pub fn select(&self) -> Result<()> {
        self.machine.perform_transition("select")
    }

    /// Perform the deselect transition.
    pub fn deselect(&self) -> Result<()> {
        self.machine.perform_transition("deselect")
    }

    /// Perform the T7 timeout transition.
    pub fn timeout_t7(&self) -> Result<()> {
        self.machine.perform_transition("timeoutT7")
    }
}
