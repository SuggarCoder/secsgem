//! GEM communication state machine.

use std::fmt;
use std::ops::Deref;
use std::sync::{Arc, Mutex, Weak};

use crate::common::{Settings, State, StateMachine, Timer, Transition};
use crate::Result;

/// States of the GEM communication state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommunicationState {
    /// Communication disabled
    Disabled,
    /// Communication enabled (parent state)
    Enabled,
    /// Not communicating
    NotCommunicating,
    /// Host initiated connect
    HostInitiatedConnect,
    /// Waiting for CR from host
    WaitCrFromHost,
    /// Equipment initiated connect
    EquipmentInitiatedConnect,
    /// Waiting for the delay before the next CR
    WaitDelay,
    /// Waiting for CRA
    WaitCra,
    /// Communicating
    Communicating,
}

struct Inner {
    machine: StateMachine<CommunicationState>,
    settings: Arc<dyn Settings>,
    wait_cra_timer: Mutex<Option<Timer>>,
    comm_delay_timer: Mutex<Option<Timer>>,
}

/// GEM communication state machine.
///
/// Entering WAIT_CRA starts a T3 timer leading to WAIT_DELAY, WAIT_DELAY waits for the establish
/// communication timeout before returning to WAIT_CRA.
#[derive(Clone)]
pub struct CommunicationStateMachine {
    inner: Arc<Inner>,
}

impl fmt::Debug for CommunicationStateMachine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.inner.machine.fmt(f)
    }
}

impl Deref for CommunicationStateMachine {
    type Target = StateMachine<CommunicationState>;

    fn deref(&self) -> &Self::Target {
        &self.inner.machine
    }
}

impl CommunicationStateMachine {
    /// Create the state machine in state DISABLED.
    pub fn new(settings: Arc<dyn Settings>) -> Self {
        use CommunicationState::*;

        let state = |state, name, parent| State {
            state,
            name,
            parent,
        };
        let states = vec![
            state(Disabled, "DISABLED", None),
            state(Enabled, "ENABLED", None),
            state(NotCommunicating, "NOT_COMMUNICATING", Some(Enabled)),
            state(
                HostInitiatedConnect,
                "HOST_INITIATED_CONNECT",
                Some(Enabled),
            ),
            state(WaitCrFromHost, "WAIT_CR_FROM_HOST", Some(Enabled)),
            state(
                EquipmentInitiatedConnect,
                "EQUIPMENT_INITIATED_CONNECT",
                Some(Enabled),
            ),
            state(WaitDelay, "WAIT_DELAY", Some(Enabled)),
            state(WaitCra, "WAIT_CRA", Some(Enabled)),
            state(Communicating, "COMMUNICATING", Some(Enabled)),
        ];

        let transition = |name, sources: Vec<CommunicationState>, destination| Transition {
            name,
            sources,
            destination,
        };
        let transitions = vec![
            transition("enable", vec![Disabled], NotCommunicating),
            transition(
                "disable",
                vec![
                    Enabled,
                    NotCommunicating,
                    Communicating,
                    EquipmentInitiatedConnect,
                    WaitDelay,
                    WaitCra,
                    HostInitiatedConnect,
                    WaitCrFromHost,
                ],
                Disabled,
            ),
            transition("select", vec![NotCommunicating], WaitCra),
            transition("communicationreqfail", vec![WaitCra], WaitDelay),
            transition("delayexpired", vec![WaitDelay], WaitCra),
            transition("messagereceived", vec![WaitDelay], WaitCra),
            transition("s1f14received", vec![WaitCra], Communicating),
            transition("communicationfail", vec![Communicating], NotCommunicating),
            transition(
                "s1f13received",
                vec![WaitCrFromHost, WaitDelay, WaitCra],
                Communicating,
            ),
        ];

        let inner = Arc::new(Inner {
            machine: StateMachine::new("CommunicationStateMachine", states, transitions, Disabled),
            settings,
            wait_cra_timer: Mutex::new(None),
            comm_delay_timer: Mutex::new(None),
        });

        let weak = Arc::downgrade(&inner);
        inner.machine.on_enter(WaitCra, move |_| {
            if let Some(inner) = weak.upgrade() {
                let weak = Arc::downgrade(&inner);
                let timer = Timer::start_secs(
                    inner.settings.timeouts().t3,
                    "secsgem_gem_waitCraTimer",
                    move || {
                        Self::timeout(&weak, "communicationreqfail");
                    },
                );
                if let Some(old) = inner
                    .wait_cra_timer
                    .lock()
                    .expect("timer lock")
                    .replace(timer)
                {
                    old.cancel();
                }
            }
        });

        let weak = Arc::downgrade(&inner);
        inner.machine.on_enter(WaitDelay, move |_| {
            if let Some(inner) = weak.upgrade() {
                let weak = Arc::downgrade(&inner);
                let timer = Timer::start_secs(
                    inner.settings.common().establish_communication_timeout(),
                    "secsgem_gem_commDelayTimer",
                    move || Self::timeout(&weak, "delayexpired"),
                );
                if let Some(old) = inner
                    .comm_delay_timer
                    .lock()
                    .expect("timer lock")
                    .replace(timer)
                {
                    old.cancel();
                }
            }
        });

        let weak = Arc::downgrade(&inner);
        inner.machine.on_leave(WaitCra, move |_| {
            if let Some(inner) = weak.upgrade() {
                if let Some(timer) = inner.wait_cra_timer.lock().expect("timer lock").take() {
                    timer.cancel();
                }
            }
        });

        let weak = Arc::downgrade(&inner);
        inner.machine.on_leave(WaitDelay, move |_| {
            if let Some(inner) = weak.upgrade() {
                if let Some(timer) = inner.comm_delay_timer.lock().expect("timer lock").take() {
                    timer.cancel();
                }
            }
        });

        Self { inner }
    }

    fn timeout(weak: &Weak<Inner>, transition: &str) {
        if let Some(inner) = weak.upgrade() {
            if let Err(err) = inner.machine.perform_transition(transition) {
                log::debug!("{err}");
            }
        }
    }

    /// Perform the enable transition.
    pub fn enable(&self) -> Result<()> {
        self.perform_transition("enable")
    }

    /// Perform the disable transition.
    pub fn disable(&self) -> Result<()> {
        self.perform_transition("disable")
    }

    /// Perform the select transition.
    pub fn select(&self) -> Result<()> {
        self.perform_transition("select")
    }

    /// Perform the messagereceived transition.
    pub fn messagereceived(&self) -> Result<()> {
        self.perform_transition("messagereceived")
    }

    /// Perform the s1f14received transition.
    pub fn s1f14received(&self) -> Result<()> {
        self.perform_transition("s1f14received")
    }

    /// Perform the communicationfail transition.
    pub fn communicationfail(&self) -> Result<()> {
        self.perform_transition("communicationfail")
    }

    /// Perform the s1f13received transition.
    pub fn s1f13received(&self) -> Result<()> {
        self.perform_transition("s1f13received")
    }
}
