//! GEM entities: alarms, collection events, reports, data values, equipment constants, remote
//! commands and status variables.

use crate::secs::{Id, Value, VarType};

/// Insertion ordered map keyed by [`Id`].
#[derive(Clone, Debug, PartialEq)]
pub struct IdMap<T> {
    entries: Vec<(Id, T)>,
}

impl<T> Default for IdMap<T> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

impl<T> IdMap<T> {
    /// Create an empty map.
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert or replace an entry.
    pub fn insert(&mut self, id: impl Into<Id>, value: T) {
        let id = id.into();
        match self.entries.iter_mut().find(|(k, _)| *k == id) {
            Some(entry) => entry.1 = value,
            None => self.entries.push((id, value)),
        }
    }

    /// Get an entry.
    pub fn get(&self, id: &Id) -> Option<&T> {
        self.entries.iter().find(|(k, _)| k == id).map(|(_, v)| v)
    }

    /// Check if an entry exists.
    pub fn contains_key(&self, id: &Id) -> bool {
        self.entries.iter().any(|(k, _)| k == id)
    }

    /// Get a mutable entry.
    pub fn get_mut(&mut self, id: &Id) -> Option<&mut T> {
        self.entries
            .iter_mut()
            .find(|(k, _)| k == id)
            .map(|(_, v)| v)
    }

    /// Remove an entry.
    pub fn remove(&mut self, id: &Id) -> Option<T> {
        let index = self.entries.iter().position(|(k, _)| k == id)?;
        Some(self.entries.remove(index).1)
    }

    /// Check if an entry exists.
    pub fn contains(&self, id: &Id) -> bool {
        self.get(id).is_some()
    }

    /// Iterate the entries.
    pub fn iter(&self) -> impl Iterator<Item = (&Id, &T)> {
        self.entries.iter().map(|(k, v)| (k, v))
    }

    /// Iterate the entries mutably.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&Id, &mut T)> {
        self.entries.iter_mut().map(|(k, v)| (&*k, v))
    }

    /// Ids of the entries.
    pub fn keys(&self) -> Vec<Id> {
        self.entries.iter().map(|(k, _)| k.clone()).collect()
    }

    /// Iterate the values.
    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.entries.iter().map(|(_, v)| v)
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Check if the map is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Remove all entries.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

impl<T> FromIterator<(Id, T)> for IdMap<T> {
    fn from_iter<I: IntoIterator<Item = (Id, T)>>(iter: I) -> Self {
        let mut map = Self::new();
        for (id, value) in iter {
            map.insert(id, value);
        }
        map
    }
}

/// Alarm definition.
#[derive(Clone, Debug, PartialEq)]
pub struct Alarm {
    /// alarm id
    pub alid: Id,
    /// name
    pub name: String,
    /// alarm text
    pub text: String,
    /// alarm code (ALCD without the set bit)
    pub code: i64,
    /// collection event triggered when the alarm is set
    pub ce_on: Id,
    /// collection event triggered when the alarm is cleared
    pub ce_off: Id,
    /// alarm is enabled (reported to the host)
    pub enabled: bool,
    /// alarm is set
    pub set: bool,
}

impl Alarm {
    /// Create an alarm.
    pub fn new(
        alid: impl Into<Id>,
        name: impl Into<String>,
        text: impl Into<String>,
        code: i64,
        ce_on: impl Into<Id>,
        ce_off: impl Into<Id>,
    ) -> Self {
        Self {
            alid: alid.into(),
            name: name.into(),
            text: text.into(),
            code,
            ce_on: ce_on.into(),
            ce_off: ce_off.into(),
            enabled: false,
            set: false,
        }
    }

    /// SECS type of the alarm id.
    pub fn id_type(&self) -> VarType {
        self.alid.default_type()
    }
}

/// Predefined collection events.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CollectionEventId {
    /// equipment went offline
    EquipmentOffline = 1,
    /// control state switched to local
    ControlStateLocal = 2,
    /// control state switched to remote
    ControlStateRemote = 3,
    /// START remote command done
    CmdStartDone = 20,
    /// STOP remote command done
    CmdStopDone = 21,
}

impl From<CollectionEventId> for Id {
    fn from(value: CollectionEventId) -> Self {
        Id::Int(value as i128)
    }
}

/// Collection event definition.
#[derive(Clone, Debug, PartialEq)]
pub struct CollectionEvent {
    /// collection event id
    pub ceid: Id,
    /// name
    pub name: String,
    /// data values of the collection event
    pub data_values: Vec<Id>,
}

impl CollectionEvent {
    /// Create a collection event.
    pub fn new(ceid: impl Into<Id>, name: impl Into<String>, data_values: Vec<Id>) -> Self {
        Self {
            ceid: ceid.into(),
            name: name.into(),
            data_values,
        }
    }

    /// SECS type of the collection event id.
    pub fn id_type(&self) -> VarType {
        self.ceid.default_type()
    }
}

/// Link between a collection event and reports.
#[derive(Clone, Debug, PartialEq)]
pub struct CollectionEventLink {
    /// linked collection event
    pub collection_event: CollectionEvent,
    /// linked report ids
    pub reports: Vec<Id>,
    /// collection event is enabled
    pub enabled: bool,
}

impl CollectionEventLink {
    /// Create a (disabled) link.
    pub fn new(collection_event: CollectionEvent, reports: Vec<Id>) -> Self {
        Self {
            collection_event,
            reports,
            enabled: false,
        }
    }
}

/// Report definition.
#[derive(Clone, Debug, PartialEq)]
pub struct CollectionEventReport {
    /// report id
    pub rptid: Id,
    /// variable ids (status variables or data values)
    pub vars: Vec<Id>,
}

impl CollectionEventReport {
    /// Create a report.
    pub fn new(rptid: impl Into<Id>, vars: Vec<Id>) -> Self {
        Self {
            rptid: rptid.into(),
            vars,
        }
    }

    /// SECS type of the report id.
    pub fn id_type(&self) -> VarType {
        self.rptid.default_type()
    }
}

/// Data value definition.
#[derive(Clone, Debug, PartialEq)]
pub struct DataValue {
    /// data value id
    pub dvid: Id,
    /// name
    pub name: String,
    /// SECS type of the value
    pub value_type: VarType,
    /// request the value with the data value callback
    pub use_callback: bool,
    /// value (used if `use_callback` is false or no callback is registered)
    pub value: Value,
}

impl DataValue {
    /// Create a data value.
    pub fn new(
        dvid: impl Into<Id>,
        name: impl Into<String>,
        value_type: VarType,
        use_callback: bool,
    ) -> Self {
        Self {
            dvid: dvid.into(),
            name: name.into(),
            value_type,
            use_callback,
            value: Value::Int(0),
        }
    }

    /// SECS type of the data value id.
    pub fn id_type(&self) -> VarType {
        self.dvid.default_type()
    }
}

/// Predefined equipment constants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EquipmentConstantId {
    /// establish communications timeout
    EstablishCommunicationsTimeout = 1,
    /// time format of the clock
    TimeFormat = 2,
}

impl From<EquipmentConstantId> for Id {
    fn from(value: EquipmentConstantId) -> Self {
        Id::Int(value as i128)
    }
}

/// Equipment constant definition.
#[derive(Clone, Debug, PartialEq)]
pub struct EquipmentConstant {
    /// equipment constant id
    pub ecid: Id,
    /// name
    pub name: String,
    /// minimum value
    pub min_value: Option<Value>,
    /// maximum value
    pub max_value: Option<Value>,
    /// default value
    pub default_value: Value,
    /// unit
    pub unit: String,
    /// SECS type of the value
    pub value_type: VarType,
    /// request/update the value with the equipment constant callbacks
    pub use_callback: bool,
    /// value
    pub value: Value,
}

impl EquipmentConstant {
    /// Create an equipment constant.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        ecid: impl Into<Id>,
        name: impl Into<String>,
        min_value: impl Into<Value>,
        max_value: impl Into<Value>,
        default_value: impl Into<Value>,
        unit: impl Into<String>,
        value_type: VarType,
        use_callback: bool,
    ) -> Self {
        let none_if_empty = |value: Value| if value.is_none() { None } else { Some(value) };
        let default_value = default_value.into();
        Self {
            ecid: ecid.into(),
            name: name.into(),
            min_value: none_if_empty(min_value.into()),
            max_value: none_if_empty(max_value.into()),
            value: default_value.clone(),
            default_value,
            unit: unit.into(),
            value_type,
            use_callback,
        }
    }

    /// SECS type of the equipment constant id.
    pub fn id_type(&self) -> VarType {
        self.ecid.default_type()
    }
}

/// Predefined remote commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RemoteCommandId {
    /// START command
    Start,
    /// STOP command
    Stop,
}

impl RemoteCommandId {
    /// Name of the command.
    pub fn name(self) -> &'static str {
        match self {
            RemoteCommandId::Start => "START",
            RemoteCommandId::Stop => "STOP",
        }
    }
}

impl From<RemoteCommandId> for Id {
    fn from(value: RemoteCommandId) -> Self {
        Id::Str(value.name().to_string())
    }
}

/// Remote command definition.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteCommand {
    /// remote command id
    pub rcmd: Id,
    /// name
    pub name: String,
    /// allowed parameter names
    pub params: Vec<String>,
    /// collection event triggered when the command is finished
    pub ce_finished: Id,
}

impl RemoteCommand {
    /// Create a remote command.
    pub fn new(
        rcmd: impl Into<Id>,
        name: impl Into<String>,
        params: Vec<String>,
        ce_finished: impl Into<Id>,
    ) -> Self {
        Self {
            rcmd: rcmd.into(),
            name: name.into(),
            params,
            ce_finished: ce_finished.into(),
        }
    }

    /// SECS type of the remote command id.
    pub fn id_type(&self) -> VarType {
        self.rcmd.default_type()
    }
}

/// Predefined status variables.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StatusVariableId {
    /// clock
    Clock = 1001,
    /// control state
    ControlState = 1002,
    /// enabled collection events
    EventsEnabled = 1003,
    /// enabled alarms
    AlarmsEnabled = 1004,
    /// set alarms
    AlarmsSet = 1005,
}

impl From<StatusVariableId> for Id {
    fn from(value: StatusVariableId) -> Self {
        Id::Int(value as i128)
    }
}

/// Status variable definition.
#[derive(Clone, Debug, PartialEq)]
pub struct StatusVariable {
    /// status variable id
    pub svid: Id,
    /// name
    pub name: String,
    /// unit
    pub unit: String,
    /// SECS type of the value
    pub value_type: VarType,
    /// request the value with the status variable callback
    pub use_callback: bool,
    /// value
    pub value: Value,
}

impl StatusVariable {
    /// Create a status variable.
    pub fn new(
        svid: impl Into<Id>,
        name: impl Into<String>,
        unit: impl Into<String>,
        value_type: VarType,
        use_callback: bool,
    ) -> Self {
        Self {
            svid: svid.into(),
            name: name.into(),
            unit: unit.into(),
            value_type,
            use_callback,
            value: Value::Int(0),
        }
    }

    /// SECS type of the status variable id.
    pub fn id_type(&self) -> VarType {
        self.svid.default_type()
    }
}
