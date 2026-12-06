//! GEM control state machine.

use std::fmt;
use std::ops::Deref;
use std::str::FromStr;
use std::sync::{Arc, Mutex};

use crate::common::{State, StateMachine, Transition};
use crate::{Error, Result};

/// States of the GEM control state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ControlState {
    /// Initial state
    Init,
    /// Control (initial decision)
    Control,
    /// Offline (initial decision)
    Offline,
    /// Equipment offline
    EquipmentOffline,
    /// Attempting to go online
    AttemptOnline,
    /// Host offline
    HostOffline,
    /// Online (initial decision)
    Online,
    /// Online, local control
    OnlineLocal,
    /// Online, remote control
    OnlineRemote,
}

/// Initial control state of the equipment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum InitialControlState {
    /// Start in EQUIPMENT_OFFLINE
    EquipmentOffline,
    /// Start in ATTEMPT_ONLINE
    #[default]
    AttemptOnline,
    /// Start in HOST_OFFLINE
    HostOffline,
    /// Start ONLINE
    Online,
}

impl FromStr for InitialControlState {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self> {
        Ok(match value {
            "EQUIPMENT_OFFLINE" => Self::EquipmentOffline,
            "ATTEMPT_ONLINE" => Self::AttemptOnline,
            "HOST_OFFLINE" => Self::HostOffline,
            "ONLINE" => Self::Online,
            other => {
                return Err(Error::value(format!(
                    "Unknown initial control state {other}"
                )))
            }
        })
    }
}

/// Online control state (local or remote).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum OnlineControlState {
    /// Local control
    Local,
    /// Remote control
    #[default]
    Remote,
}

impl FromStr for OnlineControlState {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self> {
        Ok(match value {
            "LOCAL" => Self::Local,
            "REMOTE" => Self::Remote,
            other => {
                return Err(Error::value(format!(
                    "Unknown online control state {other}"
                )))
            }
        })
    }
}

struct Inner {
    machine: StateMachine<ControlState>,
    initial_control_state: InitialControlState,
    online_control_state: Mutex<OnlineControlState>,
}

/// GEM control state machine.
///
/// ```
/// use secsgem::gem::{ControlState, ControlStateMachine, InitialControlState, OnlineControlState};
///
/// let csm = ControlStateMachine::new(InitialControlState::Online, OnlineControlState::Local);
/// csm.start().unwrap();
/// assert_eq!(csm.current(), ControlState::OnlineLocal);
/// ```
#[derive(Clone)]
pub struct ControlStateMachine {
    inner: Arc<Inner>,
}

impl fmt::Debug for ControlStateMachine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.inner.machine.fmt(f)
    }
}

impl Deref for ControlStateMachine {
    type Target = StateMachine<ControlState>;

    fn deref(&self) -> &Self::Target {
        &self.inner.machine
    }
}

impl Default for ControlStateMachine {
    fn default() -> Self {
        Self::new(
            InitialControlState::default(),
            OnlineControlState::default(),
        )
    }
}

impl ControlStateMachine {
    /// Create the state machine in state INIT.
    pub fn new(
        initial_control_state: InitialControlState,
        initial_online_control_state: OnlineControlState,
    ) -> Self {
        use ControlState::*;

        let state = |state, name| State {
            state,
            name,
            parent: None,
        };
        let states = vec![
            state(Init, "INIT"),
            state(Control, "CONTROL"),
            state(Offline, "OFFLINE"),
            state(EquipmentOffline, "EQUIPMENT_OFFLINE"),
            state(AttemptOnline, "ATTEMPT_ONLINE"),
            state(HostOffline, "HOST_OFFLINE"),
            state(Online, "ONLINE"),
            state(OnlineLocal, "ONLINE_LOCAL"),
            state(OnlineRemote, "ONLINE_REMOTE"),
        ];

        let transition = |name, sources: Vec<ControlState>, destination| Transition {
            name,
            sources,
            destination,
        };
        let transitions = vec![
            transition("start", vec![Init], Control),
            transition("initial_offline", vec![Control], Offline),
            transition("initial_equipment_offline", vec![Offline], EquipmentOffline),
            transition("initial_attempt_online", vec![Offline], AttemptOnline),
            transition("initial_host_offline", vec![Offline], HostOffline),
            transition("switch_online", vec![EquipmentOffline], AttemptOnline),
            transition(
                "attempt_online_fail_equipment_offline",
                vec![AttemptOnline],
                EquipmentOffline,
            ),
            transition(
                "attempt_online_fail_host_offline",
                vec![AttemptOnline],
                HostOffline,
            ),
            transition("attempt_online_success", vec![AttemptOnline], Online),
            transition(
                "switch_offline",
                vec![Online, OnlineLocal, OnlineRemote],
                EquipmentOffline,
            ),
            transition("initial_online", vec![Control], Online),
            transition("initial_online_local", vec![Online], OnlineLocal),
            transition("initial_online_remote", vec![Online], OnlineRemote),
            transition("switch_online_local", vec![OnlineRemote], OnlineLocal),
            transition("switch_online_remote", vec![OnlineLocal], OnlineRemote),
            transition(
                "remote_offline",
                vec![Online, OnlineLocal, OnlineRemote],
                HostOffline,
            ),
            transition("remote_online", vec![HostOffline], Online),
        ];

        let inner = Arc::new(Inner {
            machine: StateMachine::new("ControlStateMachine", states, transitions, Init),
            initial_control_state,
            online_control_state: Mutex::new(initial_online_control_state),
        });

        let weak = Arc::downgrade(&inner);
        inner.machine.on_enter(Control, move |_| {
            if let Some(inner) = weak.upgrade() {
                let transition = if inner.initial_control_state == InitialControlState::Online {
                    "initial_online"
                } else {
                    "initial_offline"
                };
                log_error(inner.machine.perform_transition(transition));
            }
        });

        let weak = Arc::downgrade(&inner);
        inner.machine.on_enter(Offline, move |_| {
            if let Some(inner) = weak.upgrade() {
                let transition = match inner.initial_control_state {
                    InitialControlState::EquipmentOffline => "initial_equipment_offline",
                    InitialControlState::AttemptOnline => "initial_attempt_online",
                    InitialControlState::HostOffline => "initial_host_offline",
                    InitialControlState::Online => return,
                };
                log_error(inner.machine.perform_transition(transition));
            }
        });

        let weak = Arc::downgrade(&inner);
        inner.machine.on_enter(Online, move |_| {
            if let Some(inner) = weak.upgrade() {
                let online = *inner.online_control_state.lock().expect("state lock");
                let transition = match online {
                    OnlineControlState::Remote => "initial_online_remote",
                    OnlineControlState::Local => "initial_online_local",
                };
                log_error(inner.machine.perform_transition(transition));
            }
        });

        Self { inner }
    }

    /// Perform the start transition.
    pub fn start(&self) -> Result<()> {
        self.perform_transition("start")
    }

    /// Perform the attempt_online_fail_host_offline transition.
    pub fn attempt_online_fail_host_offline(&self) -> Result<()> {
        self.perform_transition("attempt_online_fail_host_offline")
    }

    /// Perform the attempt_online_success transition.
    pub fn attempt_online_success(&self) -> Result<()> {
        self.perform_transition("attempt_online_success")
    }

    /// Perform the switch_online transition.
    pub fn switch_online(&self) -> Result<()> {
        self.perform_transition("switch_online")
    }

    /// Perform the switch_offline transition.
    pub fn switch_offline(&self) -> Result<()> {
        self.perform_transition("switch_offline")
    }

    /// Perform the switch_online_local transition.
    pub fn switch_online_local(&self) -> Result<()> {
        self.perform_transition("switch_online_local")?;
        *self.inner.online_control_state.lock().expect("state lock") = OnlineControlState::Local;
        Ok(())
    }

    /// Perform the switch_online_remote transition.
    pub fn switch_online_remote(&self) -> Result<()> {
        self.perform_transition("switch_online_remote")?;
        *self.inner.online_control_state.lock().expect("state lock") = OnlineControlState::Remote;
        Ok(())
    }

    /// Perform the remote_offline transition.
    pub fn remote_offline(&self) -> Result<()> {
        self.perform_transition("remote_offline")
    }

    /// Perform the remote_online transition.
    pub fn remote_online(&self) -> Result<()> {
        self.perform_transition("remote_online")
    }

    /// Check if the state is ONLINE, ONLINE_LOCAL or ONLINE_REMOTE.
    pub fn is_online(&self) -> bool {
        matches!(
            self.current(),
            ControlState::Online | ControlState::OnlineLocal | ControlState::OnlineRemote
        )
    }
}

fn log_error(result: Result<()>) {
    if let Err(err) = result {
        log::warn!("{err}");
    }
}
