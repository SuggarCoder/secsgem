//! Generic hierarchical state machine.

use std::collections::HashMap;
use std::fmt::Debug;
use std::hash::Hash;
use std::sync::{Arc, Mutex};

use crate::common::events::{CallbackId, EventData, EventProducer};
use crate::{Error, Result};

/// Definition of a state.
#[derive(Clone, Debug)]
pub struct State<S> {
    /// state identifier
    pub state: S,
    /// state name
    pub name: &'static str,
    /// parent state
    pub parent: Option<S>,
}

/// Definition of a transition.
#[derive(Clone, Debug)]
pub struct Transition<S> {
    /// transition name
    pub name: &'static str,
    /// allowed source states
    pub sources: Vec<S>,
    /// destination state
    pub destination: S,
}

/// State machine with hierarchical states.
///
/// Callbacks can be registered for entering and leaving states and for performed transitions.
/// Callbacks are called without internal locks held, so they may perform further transitions.
pub struct StateMachine<S: Copy + Eq + Hash + Debug + Send + Sync + 'static> {
    name: &'static str,
    states: Vec<State<S>>,
    transitions: Vec<Transition<S>>,
    current: Mutex<S>,
    state_events: HashMap<S, EventProducer>,
    transition_events: HashMap<&'static str, EventProducer>,
}

impl<S: Copy + Eq + Hash + Debug + Send + Sync + 'static> StateMachine<S> {
    /// Create a state machine.
    pub fn new(
        name: &'static str,
        states: Vec<State<S>>,
        transitions: Vec<Transition<S>>,
        initial: S,
    ) -> Self {
        let state_events = states
            .iter()
            .map(|s| (s.state, EventProducer::new()))
            .collect();
        let transition_events = transitions
            .iter()
            .map(|t| (t.name, EventProducer::new()))
            .collect();
        Self {
            name,
            states,
            transitions,
            current: Mutex::new(initial),
            state_events,
            transition_events,
        }
    }

    /// Get the current state.
    pub fn current(&self) -> S {
        *self.current.lock().expect("state lock")
    }

    /// Get the name of a state.
    pub fn state_name(&self, state: S) -> &'static str {
        self.states
            .iter()
            .find(|s| s.state == state)
            .map_or("UNKNOWN", |s| s.name)
    }

    /// Get the name of the current state.
    pub fn current_name(&self) -> &'static str {
        self.state_name(self.current())
    }

    /// Get the parent of a state.
    pub fn parent(&self, state: S) -> Option<S> {
        self.states
            .iter()
            .find(|s| s.state == state)
            .and_then(|s| s.parent)
    }

    /// Check if a state is active (it is the current state or a parent of it).
    pub fn is_active(&self, state: S) -> bool {
        let mut current = Some(self.current());
        while let Some(s) = current {
            if s == state {
                return true;
            }
            current = self.parent(s);
        }
        false
    }

    /// Get a transition definition by name.
    pub fn transition(&self, name: &str) -> Result<&Transition<S>> {
        self.transitions
            .iter()
            .find(|t| t.name == name)
            .ok_or_else(|| Error::UnknownTransition(name.to_string()))
    }

    /// Get the event producer of a state (events: `enter`, `leave`).
    pub fn state_events(&self, state: S) -> &EventProducer {
        self.state_events.get(&state).expect("state registered")
    }

    /// Get the event producer of a transition (events: `called`).
    pub fn transition_events(&self, name: &str) -> Result<&EventProducer> {
        self.transition_events
            .get(name)
            .ok_or_else(|| Error::UnknownTransition(name.to_string()))
    }

    /// Register a callback for entering a state.
    pub fn on_enter(
        &self,
        state: S,
        callback: impl Fn(&EventData) + Send + Sync + 'static,
    ) -> CallbackId {
        self.state_events(state).register("enter", callback)
    }

    /// Register a callback for leaving a state.
    pub fn on_leave(
        &self,
        state: S,
        callback: impl Fn(&EventData) + Send + Sync + 'static,
    ) -> CallbackId {
        self.state_events(state).register("leave", callback)
    }

    /// Register a callback for a performed transition.
    pub fn on_transition(
        &self,
        name: &str,
        callback: impl Fn(&EventData) + Send + Sync + 'static,
    ) -> Result<CallbackId> {
        Ok(self.transition_events(name)?.register("called", callback))
    }

    fn leave_chain(&self, source: S, destination: S) -> Vec<S> {
        let mut chain = vec![source];
        let mut state = source;
        let mut dest = Some(destination);
        while let Some(parent) = self.parent(state) {
            if dest.is_some_and(|d| self.parent(d) == Some(parent)) {
                break;
            }
            chain.push(parent);
            state = parent;
            dest = dest.and_then(|d| self.parent(d));
        }
        chain
    }

    fn enter_chain(&self, destination: S, source: S) -> Vec<S> {
        let mut chain = vec![destination];
        let mut state = destination;
        let mut src = Some(source);
        while let Some(parent) = self.parent(state) {
            if src.is_some_and(|s| self.parent(s) == Some(parent)) {
                break;
            }
            chain.push(parent);
            state = parent;
            src = src.and_then(|s| self.parent(s));
        }
        chain
    }

    /// Perform a transition.
    pub fn perform_transition(&self, name: &str) -> Result<()> {
        let transition = self.transition(name)?;
        let source = self.current();

        if !transition.sources.contains(&source) {
            return Err(Error::WrongSourceState {
                transition: name.to_string(),
                expected: transition
                    .sources
                    .iter()
                    .map(|s| self.state_name(*s))
                    .collect::<Vec<_>>()
                    .join("/"),
                actual: self.state_name(source).to_string(),
            });
        }

        let destination = transition.destination;
        log::debug!(
            target: "secsgem::state_machine",
            "{}: State change: {} >> {}",
            self.name,
            self.state_name(source),
            self.state_name(destination)
        );

        for state in self.leave_chain(source, destination) {
            self.state_events(state).fire("leave", EventData::new());
        }

        *self.current.lock().expect("state lock") = destination;

        for state in self.enter_chain(destination, source) {
            self.state_events(state).fire("enter", EventData::new());
        }

        self.transition_events(name)?
            .fire("called", EventData::new());

        Ok(())
    }
}

impl<S: Copy + Eq + Hash + Debug + Send + Sync + 'static> Debug for StateMachine<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}({})", self.name, self.current_name())
    }
}

/// Shared state machine.
pub type SharedStateMachine<S> = Arc<StateMachine<S>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    enum TestState {
        A,
        B,
        B1,
        B2,
    }

    fn machine() -> StateMachine<TestState> {
        StateMachine::new(
            "test",
            vec![
                State {
                    state: TestState::A,
                    name: "A",
                    parent: None,
                },
                State {
                    state: TestState::B,
                    name: "B",
                    parent: None,
                },
                State {
                    state: TestState::B1,
                    name: "B1",
                    parent: Some(TestState::B),
                },
                State {
                    state: TestState::B2,
                    name: "B2",
                    parent: Some(TestState::B),
                },
            ],
            vec![
                Transition {
                    name: "a_b1",
                    sources: vec![TestState::A],
                    destination: TestState::B1,
                },
                Transition {
                    name: "b1_b2",
                    sources: vec![TestState::B1],
                    destination: TestState::B2,
                },
                Transition {
                    name: "b_a",
                    sources: vec![TestState::B1, TestState::B2],
                    destination: TestState::A,
                },
            ],
            TestState::A,
        )
    }

    #[test]
    fn transitions_and_parent_events() {
        let sm = machine();
        let log = Arc::new(Mutex::new(Vec::new()));
        for (state, name) in [
            (TestState::B, "B"),
            (TestState::B1, "B1"),
            (TestState::B2, "B2"),
        ] {
            let l = log.clone();
            sm.on_enter(state, move |_| {
                l.lock().unwrap().push(format!("enter {name}"))
            });
            let l = log.clone();
            sm.on_leave(state, move |_| {
                l.lock().unwrap().push(format!("leave {name}"))
            });
        }

        sm.perform_transition("a_b1").unwrap();
        assert_eq!(sm.current(), TestState::B1);
        assert!(sm.is_active(TestState::B));
        sm.perform_transition("b1_b2").unwrap();
        sm.perform_transition("b_a").unwrap();

        assert_eq!(
            *log.lock().unwrap(),
            vec!["enter B1", "enter B", "leave B1", "enter B2", "leave B2", "leave B"]
        );
    }

    #[test]
    fn invalid_transitions() {
        let sm = machine();
        assert!(matches!(
            sm.perform_transition("unknown"),
            Err(Error::UnknownTransition(_))
        ));
        assert!(matches!(
            sm.perform_transition("b1_b2"),
            Err(Error::WrongSourceState { .. })
        ));
    }
}
