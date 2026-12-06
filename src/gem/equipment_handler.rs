//! GEM equipment handler.

use std::collections::HashMap;
use std::fmt;
use std::ops::Deref;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::Duration;

use super::entities::*;
use super::persistence::PersistentState;
use super::process_programs::{ppbody_value, ProcessProgramStore};
use super::spool::{SpoolEntry, SpoolQueue};
use super::{
    CommunicationState, ControlState, ControlStateMachine, GemHandler, InitialControlState,
    OnlineControlState,
};
use crate::common::helpers::call_guarded;
use crate::common::{Message, Settings};
use crate::secs::data_items::{
    ACKC5, ACKC7, ALCD, ALED, CPACK, DRACK, ERACK, HCACK, LRACK, PPGNT, RSDA, RSDC, TIACK,
};
use crate::secs::{DataFormat, Id, StreamFunction, Value, VarType, Variable};
use crate::{vdict, Error, Result};

/// Callback requesting the value of a status variable.
pub type StatusVariableCallback =
    Arc<dyn Fn(&GemEquipmentHandler, &Id, &StatusVariable) -> Result<Variable> + Send + Sync>;
/// Callback requesting the value of a data value.
pub type DataValueCallback =
    Arc<dyn Fn(&GemEquipmentHandler, &Id, &DataValue) -> Result<Variable> + Send + Sync>;
/// Callback requesting the value of an equipment constant.
pub type EquipmentConstantRequestCallback =
    Arc<dyn Fn(&GemEquipmentHandler, &Id, &EquipmentConstant) -> Result<Variable> + Send + Sync>;
/// Callback for an updated equipment constant value.
pub type EquipmentConstantUpdateCallback =
    Arc<dyn Fn(&GemEquipmentHandler, &Id, &EquipmentConstant, &Value) + Send + Sync>;
/// Callback for S2F31 (date and time set), see
/// [`GemEquipmentHandler::set_time_set_callback`].
pub type TimeSetCallback =
    Arc<dyn Fn(&GemEquipmentHandler, chrono::DateTime<chrono::Local>) -> bool + Send + Sync>;

/// Callback for remote commands (S2F41), see
/// [`GemEquipmentHandler::register_remote_command_callback`].
pub type RemoteCommandCallback =
    Arc<dyn Fn(&GemEquipmentHandler, &[(String, Value)]) -> RemoteCommandReply + Send + Sync>;

/// Result of a remote command callback, sent to the host as S2F42.
///
/// A callback can return an `HCACK` value directly (`HCACK::ACK`, ...), it is converted into a
/// reply without parameter errors:
///
/// ```
/// use secsgem::gem::RemoteCommandReply;
/// use secsgem::secs::data_items::{CPACK, HCACK};
///
/// let reply: RemoteCommandReply = HCACK::ACK.into();
/// assert_eq!(reply.hcack, HCACK::ACK);
///
/// let reply = RemoteCommandReply::new(HCACK::PARAMETER_INVALID)
///     .with_parameter_error("TEMPERATURE", CPACK::CPVAL_ILLEGAL_VALUE);
/// assert_eq!(reply.parameters.len(), 1);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteCommandReply {
    /// host command acknowledge code (`HCACK`)
    pub hcack: i64,
    /// parameters with errors and their acknowledge codes (`CPNAME`, `CPACK`)
    pub parameters: Vec<(String, i64)>,
}

impl RemoteCommandReply {
    /// Create a reply without parameter errors.
    pub fn new(hcack: i64) -> Self {
        Self {
            hcack,
            parameters: Vec::new(),
        }
    }

    /// Add an error for a parameter.
    pub fn with_parameter_error(mut self, name: impl Into<String>, cpack: i64) -> Self {
        self.parameters.push((name.into(), cpack));
        self
    }
}

impl From<i64> for RemoteCommandReply {
    fn from(hcack: i64) -> Self {
        Self::new(hcack)
    }
}

/// Data managed by the equipment handler.
///
/// Access it with [`GemEquipmentHandler::data`]; don't hold the guard while calling other handler
/// methods.
#[derive(Debug, Clone)]
pub struct EquipmentData {
    /// alarms
    pub alarms: IdMap<Alarm>,
    /// available collection events
    pub collection_events: IdMap<CollectionEvent>,
    /// reports defined by the host
    pub registered_reports: IdMap<CollectionEventReport>,
    /// collection event links defined by the host
    pub registered_collection_events: IdMap<CollectionEventLink>,
    /// data values
    pub data_values: IdMap<DataValue>,
    /// equipment constants
    pub equipment_constants: IdMap<EquipmentConstant>,
    /// remote commands
    pub remote_commands: IdMap<RemoteCommand>,
    /// status variables
    pub status_variables: IdMap<StatusVariable>,
    /// clock time format (0: YYMMDDhhmmss, 1: YYYYMMDDhhmmsscc, 2: ISO 8601)
    pub time_format: i64,
}

impl Default for EquipmentData {
    fn default() -> Self {
        use CollectionEventId as Ce;

        let collection_events = [
            CollectionEvent::new(Ce::EquipmentOffline, "EquipmentOffline", vec![]),
            CollectionEvent::new(Ce::ControlStateLocal, "ControlStateLocal", vec![]),
            CollectionEvent::new(Ce::ControlStateRemote, "ControlStateRemote", vec![]),
            CollectionEvent::new(Ce::CmdStartDone, "CmdStartDone", vec![]),
            CollectionEvent::new(Ce::CmdStopDone, "CmdStopDone", vec![]),
        ]
        .into_iter()
        .map(|ce| (ce.ceid.clone(), ce))
        .collect();

        let equipment_constants = [
            EquipmentConstant::new(
                EquipmentConstantId::EstablishCommunicationsTimeout,
                "EstablishCommunicationsTimeout",
                10,
                120,
                10,
                "sec",
                VarType::I2,
                true,
            ),
            EquipmentConstant::new(
                EquipmentConstantId::TimeFormat,
                "TimeFormat",
                0,
                2,
                1,
                "",
                VarType::I4,
                true,
            ),
        ]
        .into_iter()
        .map(|ec| (ec.ecid.clone(), ec))
        .collect();

        let remote_commands = [
            RemoteCommand::new(RemoteCommandId::Start, "Start", vec![], Ce::CmdStartDone),
            RemoteCommand::new(RemoteCommandId::Stop, "Stop", vec![], Ce::CmdStopDone),
        ]
        .into_iter()
        .map(|rc| (rc.rcmd.clone(), rc))
        .collect();

        let status_variables = [
            StatusVariable::new(StatusVariableId::Clock, "Clock", "", VarType::String, true),
            StatusVariable::new(
                StatusVariableId::ControlState,
                "ControlState",
                "",
                VarType::Binary,
                true,
            ),
            StatusVariable::new(
                StatusVariableId::EventsEnabled,
                "EventsEnabled",
                "",
                VarType::Array,
                true,
            ),
            StatusVariable::new(
                StatusVariableId::AlarmsEnabled,
                "AlarmsEnabled",
                "",
                VarType::Array,
                true,
            ),
            StatusVariable::new(
                StatusVariableId::AlarmsSet,
                "AlarmsSet",
                "",
                VarType::Array,
                true,
            ),
        ]
        .into_iter()
        .map(|sv| (sv.svid.clone(), sv))
        .collect();

        Self {
            alarms: IdMap::new(),
            collection_events,
            registered_reports: IdMap::new(),
            registered_collection_events: IdMap::new(),
            data_values: IdMap::new(),
            equipment_constants,
            remote_commands,
            status_variables,
            time_format: 1,
        }
    }
}

/// GEM equipment handler.
///
/// Implements alarms, clock, data values, equipment constants, remote control, the control state
/// model, collection events and status data collection.
pub struct GemEquipmentHandler {
    gem: Arc<GemHandler>,
    weak: Weak<GemEquipmentHandler>,
    data: Mutex<EquipmentData>,
    control_state: ControlStateMachine,
    sv_callback: Mutex<Option<StatusVariableCallback>>,
    dv_callback: Mutex<Option<DataValueCallback>>,
    ec_request_callback: Mutex<Option<EquipmentConstantRequestCallback>>,
    ec_update_callback: Mutex<Option<EquipmentConstantUpdateCallback>>,
    rcmd_callbacks: Mutex<HashMap<String, RemoteCommandCallback>>,
    spool: Mutex<SpoolQueue>,
    spool_condition: Condvar,
    process_programs: Mutex<Option<Arc<dyn ProcessProgramStore>>>,
    time_set_callback: Mutex<Option<TimeSetCallback>>,
    clock_offset: Mutex<chrono::TimeDelta>,
    state_file: Mutex<Option<std::path::PathBuf>>,
}

impl fmt::Debug for GemEquipmentHandler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GemEquipmentHandler {:?}", self.gem.serialize_data())
    }
}

impl Deref for GemEquipmentHandler {
    type Target = GemHandler;

    fn deref(&self) -> &Self::Target {
        &self.gem
    }
}

fn number_value(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 1e30 {
        Value::Int(value as i128)
    } else {
        Value::Float(value)
    }
}

fn field(function: &StreamFunction, name: &str) -> Value {
    function.field(name).map(|v| v.get()).unwrap_or(Value::None)
}

fn var_field(var: &Variable, name: &str) -> Value {
    var.field(name).map(|v| v.get()).unwrap_or(Value::None)
}

fn ids(value: &Value) -> Vec<Id> {
    value
        .as_list()
        .map(|items| items.iter().filter_map(Id::from_value).collect())
        .unwrap_or_default()
}

fn id_values(ids: &[Id]) -> Value {
    Value::List(ids.iter().map(Value::from).collect())
}

macro_rules! register {
    ($handler:expr, $stream:expr, $function:expr, $method:ident) => {{
        let weak = $handler.weak.clone();
        $handler
            .gem
            .secs()
            .register_default($stream, $function, move |_, message| match weak.upgrade() {
                Some(handler) => handler.$method(message),
                None => Ok(None),
            });
    }};
}

impl GemEquipmentHandler {
    /// Create an equipment handler with the default control state (ATTEMPT_ONLINE, REMOTE).
    pub fn new(settings: Arc<dyn Settings>) -> Arc<Self> {
        Self::with_control_state(
            settings,
            InitialControlState::default(),
            OnlineControlState::default(),
        )
    }

    /// Create an equipment handler with an initial control state.
    pub fn with_control_state(
        settings: Arc<dyn Settings>,
        initial_control_state: InitialControlState,
        initial_online_control_state: OnlineControlState,
    ) -> Arc<Self> {
        let handler = Arc::new_cyclic(|weak| Self {
            gem: GemHandler::new(settings, false),
            weak: weak.clone(),
            data: Mutex::new(EquipmentData::default()),
            control_state: ControlStateMachine::new(
                initial_control_state,
                initial_online_control_state,
            ),
            sv_callback: Mutex::new(None),
            dv_callback: Mutex::new(None),
            ec_request_callback: Mutex::new(None),
            ec_update_callback: Mutex::new(None),
            rcmd_callbacks: Mutex::new(HashMap::new()),
            spool: Mutex::new(SpoolQueue::default()),
            spool_condition: Condvar::new(),
            process_programs: Mutex::new(None),
            time_set_callback: Mutex::new(None),
            clock_offset: Mutex::new(chrono::TimeDelta::zero()),
            state_file: Mutex::new(None),
        });

        let weak = handler.weak.clone();
        handler
            .events()
            .register("handler_communicating", move |_| {
                if let Some(handler) = weak.upgrade() {
                    handler.spool_condition.notify_all();
                }
            });

        register!(handler, 1, 3, on_s01f03);
        register!(handler, 1, 11, on_s01f11);
        register!(handler, 1, 15, on_s01f15);
        register!(handler, 1, 17, on_s01f17);
        register!(handler, 2, 13, on_s02f13);
        register!(handler, 2, 15, on_s02f15);
        register!(handler, 2, 29, on_s02f29);
        register!(handler, 2, 33, on_s02f33);
        register!(handler, 2, 35, on_s02f35);
        register!(handler, 2, 37, on_s02f37);
        register!(handler, 2, 41, on_s02f41);
        register!(handler, 5, 3, on_s05f03);
        register!(handler, 5, 5, on_s05f05);
        register!(handler, 5, 7, on_s05f07);
        register!(handler, 6, 15, on_s06f15);
        register!(handler, 6, 23, on_s06f23);
        register!(handler, 2, 17, on_s02f17);
        register!(handler, 2, 31, on_s02f31);
        register!(handler, 7, 1, on_s07f01);
        register!(handler, 7, 3, on_s07f03);
        register!(handler, 7, 5, on_s07f05);
        register!(handler, 7, 17, on_s07f17);
        register!(handler, 7, 19, on_s07f19);

        let weak = handler.weak.clone();
        handler
            .control_state
            .on_enter(ControlState::AttemptOnline, move |_| {
                if let Some(handler) = weak.upgrade() {
                    handler.on_control_state_attempt_online();
                }
            });

        for (transition, ceid) in [
            ("initial_online_local", CollectionEventId::ControlStateLocal),
            ("switch_online_local", CollectionEventId::ControlStateLocal),
            (
                "initial_online_remote",
                CollectionEventId::ControlStateRemote,
            ),
            (
                "switch_online_remote",
                CollectionEventId::ControlStateRemote,
            ),
        ] {
            let weak = handler.weak.clone();
            let registered = handler.control_state.on_transition(transition, move |_| {
                if let Some(handler) = weak.upgrade() {
                    handler.trigger_collection_events(vec![ceid.into()]);
                }
            });
            if let Err(err) = registered {
                log::error!("{err}");
            }
        }

        if let Err(err) = handler.control_state.start() {
            log::error!("{err}");
        }

        handler
    }

    /// The GEM handler.
    pub fn gem(&self) -> &Arc<GemHandler> {
        &self.gem
    }

    /// The control state machine.
    pub fn control_state(&self) -> &ControlStateMachine {
        &self.control_state
    }

    /// Access the equipment data (status variables, alarms, ...).
    pub fn data(&self) -> MutexGuard<'_, EquipmentData> {
        self.data.lock().expect("equipment data lock")
    }

    /// Add or replace a status variable.
    pub fn add_status_variable(&self, status_variable: StatusVariable) {
        self.data()
            .status_variables
            .insert(status_variable.svid.clone(), status_variable);
    }

    /// Add or replace a data value.
    pub fn add_data_value(&self, data_value: DataValue) {
        self.data()
            .data_values
            .insert(data_value.dvid.clone(), data_value);
    }

    /// Add or replace a collection event.
    pub fn add_collection_event(&self, collection_event: CollectionEvent) {
        self.data()
            .collection_events
            .insert(collection_event.ceid.clone(), collection_event);
    }

    /// Add or replace an equipment constant.
    pub fn add_equipment_constant(&self, equipment_constant: EquipmentConstant) {
        self.data()
            .equipment_constants
            .insert(equipment_constant.ecid.clone(), equipment_constant);
    }

    /// Add or replace an alarm.
    pub fn add_alarm(&self, alarm: Alarm) {
        self.data().alarms.insert(alarm.alid.clone(), alarm);
    }

    /// Add or replace a remote command.
    pub fn add_remote_command(&self, remote_command: RemoteCommand) {
        self.data()
            .remote_commands
            .insert(remote_command.rcmd.clone(), remote_command);
    }

    /// Set the callback requesting status variable values (default: the stored value).
    pub fn set_status_variable_callback(
        &self,
        callback: impl Fn(&GemEquipmentHandler, &Id, &StatusVariable) -> Result<Variable>
            + Send
            + Sync
            + 'static,
    ) {
        *self.sv_callback.lock().expect("callback lock") = Some(Arc::new(callback));
    }

    /// Set the callback requesting data value values (default: the stored value).
    pub fn set_data_value_callback(
        &self,
        callback: impl Fn(&GemEquipmentHandler, &Id, &DataValue) -> Result<Variable>
            + Send
            + Sync
            + 'static,
    ) {
        *self.dv_callback.lock().expect("callback lock") = Some(Arc::new(callback));
    }

    /// Set the callback requesting equipment constant values (default: the stored value).
    pub fn set_equipment_constant_request_callback(
        &self,
        callback: impl Fn(&GemEquipmentHandler, &Id, &EquipmentConstant) -> Result<Variable>
            + Send
            + Sync
            + 'static,
    ) {
        *self.ec_request_callback.lock().expect("callback lock") = Some(Arc::new(callback));
    }

    /// Set the callback for updated equipment constant values (default: store the value).
    pub fn set_equipment_constant_update_callback(
        &self,
        callback: impl Fn(&GemEquipmentHandler, &Id, &EquipmentConstant, &Value) + Send + Sync + 'static,
    ) {
        *self.ec_update_callback.lock().expect("callback lock") = Some(Arc::new(callback));
    }

    /// Register the callback for a remote command.
    ///
    /// The callback is called when the host sends the command (S2F41). It runs the command and
    /// returns the `HCACK` (or a [`RemoteCommandReply`] with parameter errors), which is sent to
    /// the host as S2F42 after the callback returned. The callback runs on the message handler
    /// thread, so it can block until the command was confirmed; other messages from the host
    /// are handled after it returns.
    ///
    /// If the callback returns `HCACK::ACK`, the command's "finished" collection event is
    /// triggered after S2F42 was sent. With `HCACK::ACK_FINISH_LATER` the application triggers
    /// it with [`trigger_collection_events`](Self::trigger_collection_events) once done.
    pub fn register_remote_command_callback<R: Into<RemoteCommandReply>>(
        &self,
        rcmd: impl Into<String>,
        callback: impl Fn(&GemEquipmentHandler, &[(String, Value)]) -> R + Send + Sync + 'static,
    ) {
        self.rcmd_callbacks.lock().expect("callback lock").insert(
            rcmd.into(),
            Arc::new(
                move |handler: &GemEquipmentHandler, params: &[(String, Value)]| {
                    callback(handler, params).into()
                },
            ),
        );
    }

    /// Unregister the callback for a remote command.
    pub fn unregister_remote_command_callback(&self, rcmd: &str) {
        self.rcmd_callbacks
            .lock()
            .expect("callback lock")
            .remove(rcmd);
    }

    fn item_format(&self, name: &str) -> Result<DataFormat> {
        self.data_items()
            .item(name)
            .map(DataFormat::item)
            .ok_or_else(|| Error::key(format!("unknown data item {name}")))
    }

    // ---------------------------------------------------------------- clock

    /// Get the clock in the configured time format.
    pub fn get_clock(&self) -> String {
        let now = self.clock();
        match self.data().time_format {
            0 => now.format("%y%m%d%H%M%S").to_string(),
            2 => now.to_rfc3339_opts(chrono::SecondsFormat::Micros, false),
            _ => format!(
                "{}{:02}",
                now.format("%Y%m%d%H%M%S"),
                now.timestamp_subsec_micros() / 10_000
            ),
        }
    }

    // ---------------------------------------------------------------- state models

    /// Numeric id of the control state (1-5, -1 for transitional states).
    pub fn control_state_id(&self) -> i64 {
        match self.control_state.current() {
            ControlState::EquipmentOffline => 1,
            ControlState::AttemptOnline => 2,
            ControlState::HostOffline => 3,
            ControlState::OnlineLocal => 4,
            ControlState::OnlineRemote => 5,
            _ => -1,
        }
    }

    fn on_control_state_attempt_online(&self) {
        let success = self.gem.communication_state().current() == CommunicationState::Communicating
            && matches!(
                self.are_you_there(),
                Ok(Some(response)) if response.header.stream() == 1 && response.header.function() == 2
            );

        let result = if success {
            self.control_state.attempt_online_success()
        } else {
            self.control_state.attempt_online_fail_host_offline()
        };

        if let Err(err) = result {
            log::warn!("{err}");
        }
    }

    /// Switch the control state online (from EQUIPMENT_OFFLINE).
    pub fn control_switch_online(&self) -> Result<()> {
        self.control_state.switch_online()
    }

    /// Switch the control state offline.
    pub fn control_switch_offline(&self) -> Result<()> {
        self.control_state.switch_offline()?;
        self.trigger_collection_events(vec![CollectionEventId::EquipmentOffline.into()]);
        Ok(())
    }

    /// Switch the control state to online local.
    pub fn control_switch_online_local(&self) -> Result<()> {
        self.control_state.switch_online_local()
    }

    /// Switch the control state to online remote.
    pub fn control_switch_online_remote(&self) -> Result<()> {
        self.control_state.switch_online_remote()
    }

    fn on_s01f15(&self, _message: &Message) -> Result<Option<StreamFunction>> {
        if self.control_state.is_online() {
            self.control_state.remote_offline()?;
            self.trigger_collection_events(vec![CollectionEventId::EquipmentOffline.into()]);
        }
        self.stream_function_with(1, 16, 0).map(Some)
    }

    fn on_s01f17(&self, _message: &Message) -> Result<Option<StreamFunction>> {
        let onlack = if self.control_state.current() == ControlState::HostOffline {
            self.control_state.remote_online()?;
            0
        } else if self.control_state.is_online() {
            2
        } else {
            1
        };
        self.stream_function_with(1, 18, onlack).map(Some)
    }

    // ---------------------------------------------------------------- status variables

    fn enabled_events(&self) -> Vec<Id> {
        self.data()
            .registered_collection_events
            .iter()
            .filter(|(_, link)| link.enabled)
            .map(|(id, _)| id.clone())
            .collect()
    }

    fn alarms_where(&self, predicate: impl Fn(&Alarm) -> bool) -> Vec<Id> {
        self.data()
            .alarms
            .iter()
            .filter(|(_, alarm)| predicate(alarm))
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Get the value of a status variable.
    pub fn get_sv_value(&self, status_variable: &StatusVariable) -> Result<Variable> {
        let svid = &status_variable.svid;
        let id_list = |ids: Vec<Id>| Variable::array(self.item_format("SV")?, id_values(&ids));

        if *svid == StatusVariableId::Clock.into() {
            status_variable.value_type.with(self.get_clock())
        } else if *svid == StatusVariableId::ControlState.into() {
            status_variable.value_type.with(self.control_state_id())
        } else if *svid == StatusVariableId::EventsEnabled.into() {
            id_list(self.enabled_events())
        } else if *svid == StatusVariableId::AlarmsEnabled.into() {
            id_list(self.alarms_where(|a| a.enabled))
        } else if *svid == StatusVariableId::AlarmsSet.into() {
            id_list(self.alarms_where(|a| a.set))
        } else {
            let callback = self.sv_callback.lock().expect("callback lock").clone();
            match callback {
                Some(callback) if status_variable.use_callback => {
                    callback(self, svid, status_variable)
                }
                _ => status_variable
                    .value_type
                    .with(status_variable.value.clone()),
            }
        }
    }

    /// Get the value of a data value.
    pub fn get_dv_value(&self, data_value: &DataValue) -> Result<Variable> {
        let callback = self.dv_callback.lock().expect("callback lock").clone();
        match callback {
            Some(callback) if data_value.use_callback => {
                callback(self, &data_value.dvid, data_value)
            }
            _ => data_value.value_type.with(data_value.value.clone()),
        }
    }

    fn requested_ids(&self, message: &Message) -> Result<Vec<Value>> {
        let function = self.decode(Some(message))?;
        Ok(function
            .get()
            .as_list()
            .map(<[Value]>::to_vec)
            .unwrap_or_default())
    }

    fn on_s01f03(&self, message: &Message) -> Result<Option<StreamFunction>> {
        let requested = self.requested_ids(message)?;

        let status_variables: Vec<Option<StatusVariable>> = {
            let data = self.data();
            if requested.is_empty() {
                data.status_variables.values().cloned().map(Some).collect()
            } else {
                requested
                    .iter()
                    .map(|id| {
                        Id::from_value(id).and_then(|id| data.status_variables.get(&id).cloned())
                    })
                    .collect()
            }
        };

        let mut responses = Vec::new();
        for status_variable in status_variables {
            let var = match status_variable {
                Some(status_variable) => self.get_sv_value(&status_variable)?,
                None => Variable::array(self.item_format("SV")?, Value::List(vec![]))?,
            };
            responses.push(Value::from(var));
        }

        self.stream_function_with(1, 4, responses).map(Some)
    }

    fn on_s01f11(&self, message: &Message) -> Result<Option<StreamFunction>> {
        let requested = self.requested_ids(message)?;
        let data = self.data();

        let describe = |sv: &StatusVariable| {
            vdict! {"SVID" => &sv.svid, "SVNAME" => sv.name.as_str(), "UNITS" => sv.unit.as_str()}
        };

        let responses: Vec<Value> = if requested.is_empty() {
            data.status_variables.values().map(describe).collect()
        } else {
            requested
                .iter()
                .map(
                    |id| match Id::from_value(id).and_then(|id| data.status_variables.get(&id)) {
                        Some(sv) => describe(sv),
                        None => vdict! {"SVID" => id, "SVNAME" => "", "UNITS" => ""},
                    },
                )
                .collect()
        };
        drop(data);

        self.stream_function_with(1, 12, responses).map(Some)
    }

    // ---------------------------------------------------------------- equipment constants

    /// Get the value of an equipment constant.
    pub fn get_ec_value(&self, equipment_constant: &EquipmentConstant) -> Result<Variable> {
        let ecid = &equipment_constant.ecid;
        if *ecid == EquipmentConstantId::EstablishCommunicationsTimeout.into() {
            return equipment_constant.value_type.with(number_value(
                self.settings().common().establish_communication_timeout(),
            ));
        }
        if *ecid == EquipmentConstantId::TimeFormat.into() {
            let time_format = self.data().time_format;
            return equipment_constant.value_type.with(time_format);
        }

        let callback = self
            .ec_request_callback
            .lock()
            .expect("callback lock")
            .clone();
        match callback {
            Some(callback) if equipment_constant.use_callback => {
                callback(self, ecid, equipment_constant)
            }
            _ => equipment_constant
                .value_type
                .with(equipment_constant.value.clone()),
        }
    }

    /// Set the value of an equipment constant.
    pub fn set_ec_value(&self, equipment_constant: &EquipmentConstant, value: Value) {
        let ecid = &equipment_constant.ecid;
        if *ecid == EquipmentConstantId::EstablishCommunicationsTimeout.into() {
            if let Some(timeout) = value.as_float() {
                self.settings()
                    .common()
                    .set_establish_communication_timeout(timeout.trunc());
            }
        }
        if *ecid == EquipmentConstantId::TimeFormat.into() {
            if let Some(time_format) = value.as_float() {
                self.data().time_format = time_format.trunc() as i64;
            }
        }

        let callback = self
            .ec_update_callback
            .lock()
            .expect("callback lock")
            .clone();
        match callback {
            Some(callback) if equipment_constant.use_callback => {
                callback(self, ecid, equipment_constant, &value)
            }
            _ => {
                if let Some(constant) = self.data().equipment_constants.get_mut(ecid) {
                    constant.value = value;
                }
            }
        }
        self.persist_state();
    }

    fn on_s02f13(&self, message: &Message) -> Result<Option<StreamFunction>> {
        let requested = self.requested_ids(message)?;

        let constants: Vec<Option<EquipmentConstant>> = {
            let data = self.data();
            if requested.is_empty() {
                data.equipment_constants
                    .values()
                    .cloned()
                    .map(Some)
                    .collect()
            } else {
                requested
                    .iter()
                    .map(|id| {
                        Id::from_value(id).and_then(|id| data.equipment_constants.get(&id).cloned())
                    })
                    .collect()
            }
        };

        let mut responses = Vec::new();
        for constant in constants {
            let var = match constant {
                Some(constant) => self.get_ec_value(&constant)?,
                None => Variable::array(self.item_format("ECV")?, Value::List(vec![]))?,
            };
            responses.push(Value::from(var));
        }

        self.stream_function_with(2, 14, responses).map(Some)
    }

    fn on_s02f15(&self, message: &Message) -> Result<Option<StreamFunction>> {
        let function = self.decode(Some(message))?;

        let mut eac = 0;
        let mut updates = Vec::new();
        {
            let data = self.data();
            for item in function.children() {
                let ecid = var_field(item, "ECID");
                let ecv = var_field(item, "ECV");
                match Id::from_value(&ecid).and_then(|id| data.equipment_constants.get(&id)) {
                    None => eac = 1,
                    Some(constant) => {
                        let value = ecv.as_float();
                        if let (Some(min), Some(value)) =
                            (constant.min_value.as_ref().and_then(Value::as_float), value)
                        {
                            if value < min {
                                eac = 3;
                            }
                        }
                        if let (Some(max), Some(value)) =
                            (constant.max_value.as_ref().and_then(Value::as_float), value)
                        {
                            if value > max {
                                eac = 3;
                            }
                        }
                        updates.push((constant.clone(), ecv));
                    }
                }
            }
        }

        if eac == 0 {
            for (constant, value) in updates {
                self.set_ec_value(&constant, value);
            }
        }

        self.stream_function_with(2, 16, eac).map(Some)
    }

    fn on_s02f29(&self, message: &Message) -> Result<Option<StreamFunction>> {
        let requested = self.requested_ids(message)?;
        let data = self.data();

        let describe = |ec: &EquipmentConstant| {
            vdict! {
                "ECID" => &ec.ecid,
                "ECNAME" => ec.name.as_str(),
                "ECMIN" => ec.min_value.clone().unwrap_or_else(|| Value::from("")),
                "ECMAX" => ec.max_value.clone().unwrap_or_else(|| Value::from("")),
                "ECDEF" => ec.default_value.clone(),
                "UNITS" => ec.unit.as_str(),
            }
        };

        let responses: Vec<Value> = if requested.is_empty() {
            data.equipment_constants.values().map(describe).collect()
        } else {
            requested
                .iter()
                .map(|id| match Id::from_value(id).and_then(|id| data.equipment_constants.get(&id)) {
                    Some(ec) => describe(ec),
                    None => vdict! {
                        "ECID" => id, "ECNAME" => "", "ECMIN" => "", "ECMAX" => "", "ECDEF" => "", "UNITS" => ""
                    },
                })
                .collect()
        };
        drop(data);

        self.stream_function_with(2, 30, responses).map(Some)
    }

    // ---------------------------------------------------------------- collection events

    /// Name of a collection event ("" if unknown).
    pub fn get_ceid_name(&self, ceid: &Id) -> String {
        self.data()
            .collection_events
            .get(ceid)
            .map(|ce| ce.name.clone())
            .unwrap_or_default()
    }

    /// Trigger collection events, queueing S6F11 for the enabled ones.
    ///
    /// The report data is collected when this is called, the messages are sent in order by the
    /// spool thread (see [`enable_spool`](Self::enable_spool)).
    pub fn trigger_collection_events(&self, ceids: Vec<Id>) {
        // check and build the events at trigger time, only sending happens in the background
        let mut functions = Vec::new();
        for ceid in ceids {
            let enabled = self
                .data()
                .registered_collection_events
                .get(&ceid)
                .is_some_and(|link| link.enabled);
            if !enabled {
                continue;
            }

            let result = self.build_collection_event(&ceid).and_then(|reports| {
                self.stream_function_with(
                    6,
                    11,
                    vdict! {"DATAID" => 1, "CEID" => &ceid, "RPT" => reports},
                )
            });
            match result {
                Ok(function) => functions.push(function),
                Err(err) => log::error!("failed to build collection event {ceid}: {err}"),
            }
        }

        for function in functions {
            if let Err(err) = self.queue_message(&function) {
                log::error!("failed to queue collection event: {err}");
            }
        }
    }

    fn build_collection_event(&self, ceid: &Id) -> Result<Vec<Value>> {
        enum Source {
            Sv(StatusVariable),
            Dv(DataValue),
        }

        let reports: Vec<(Id, Vec<Source>)> = {
            let data = self.data();
            let Some(link) = data.registered_collection_events.get(ceid) else {
                return Ok(Vec::new());
            };

            link.reports
                .iter()
                .filter_map(|rptid| {
                    data.registered_reports
                        .get(rptid)
                        .map(|report| (rptid, report))
                })
                .map(|(rptid, report)| {
                    let sources = report
                        .vars
                        .iter()
                        .filter_map(|var| {
                            data.status_variables
                                .get(var)
                                .cloned()
                                .map(Source::Sv)
                                .or_else(|| data.data_values.get(var).cloned().map(Source::Dv))
                        })
                        .collect();
                    (rptid.clone(), sources)
                })
                .collect()
        };

        let mut result = Vec::new();
        for (rptid, sources) in reports {
            let mut variables = Vec::new();
            for source in sources {
                let var = match source {
                    Source::Sv(sv) => self.get_sv_value(&sv)?,
                    Source::Dv(dv) => self.get_dv_value(&dv)?,
                };
                variables.push(Value::from(var));
            }
            result.push(vdict! {"RPTID" => &rptid, "V" => variables});
        }

        Ok(result)
    }

    fn on_s02f33(&self, message: &Message) -> Result<Option<StreamFunction>> {
        let function = self.decode(Some(message))?;
        let reports: Vec<(Id, Vec<Id>)> = function
            .field("DATA")
            .map(|data| {
                data.children()
                    .filter_map(|report| {
                        let rptid = Id::from_value(&var_field(report, "RPTID"))?;
                        Some((rptid, ids(&var_field(report, "VID"))))
                    })
                    .collect()
            })
            .unwrap_or_default();

        let mut data = self.data();

        let mut drack = DRACK::ACK;
        for (rptid, vids) in &reports {
            if data.registered_reports.contains(rptid) && !vids.is_empty() {
                drack = DRACK::RPTID_REDEFINED;
            } else {
                for vid in vids {
                    if !data.data_values.contains(vid) && !data.status_variables.contains(vid) {
                        drack = DRACK::VID_UNKNOWN;
                    }
                }
            }
        }

        if drack == DRACK::ACK {
            if reports.is_empty() {
                data.registered_collection_events.clear();
                data.registered_reports.clear();
            }

            for (rptid, vids) in reports {
                if vids.is_empty() {
                    let linked: Vec<Id> = data.registered_collection_events.keys();
                    for ceid in linked {
                        let remove = match data.registered_collection_events.get_mut(&ceid) {
                            Some(link) if link.reports.contains(&rptid) => {
                                link.reports.retain(|r| *r != rptid);
                                link.reports.is_empty()
                            }
                            _ => false,
                        };
                        if remove {
                            data.registered_collection_events.remove(&ceid);
                        }
                    }
                    data.registered_reports.remove(&rptid);
                } else {
                    data.registered_reports
                        .insert(rptid.clone(), CollectionEventReport::new(rptid, vids));
                }
            }
        }
        drop(data);

        self.persist_state();
        self.stream_function_with(2, 34, drack).map(Some)
    }

    fn on_s02f35(&self, message: &Message) -> Result<Option<StreamFunction>> {
        let function = self.decode(Some(message))?;
        let events: Vec<(Value, Vec<Id>)> = function
            .field("DATA")
            .map(|data| {
                data.children()
                    .map(|event| (var_field(event, "CEID"), ids(&var_field(event, "RPTID"))))
                    .collect()
            })
            .unwrap_or_default();

        let mut data = self.data();

        let mut lrack = LRACK::ACK;
        for (ceid, rptids) in &events {
            let ceid = Id::from_value(ceid);
            if !ceid
                .as_ref()
                .is_some_and(|id| data.collection_events.contains(id))
            {
                lrack = LRACK::CEID_UNKNOWN;
            }
            for rptid in rptids {
                if let Some(link) = ceid
                    .as_ref()
                    .and_then(|id| data.registered_collection_events.get(id))
                {
                    if link.reports.contains(rptid) {
                        lrack = LRACK::CEID_LINKED;
                    }
                }
                if !data.registered_reports.contains(rptid) {
                    lrack = LRACK::RPTID_UNKNOWN;
                }
            }
        }

        if lrack == LRACK::ACK {
            for (ceid, rptids) in events {
                let Some(ceid) = Id::from_value(&ceid) else {
                    continue;
                };
                if rptids.is_empty() {
                    data.registered_collection_events.remove(&ceid);
                } else if let Some(link) = data.registered_collection_events.get_mut(&ceid) {
                    link.reports.extend(rptids);
                } else if let Some(collection_event) = data.collection_events.get(&ceid).cloned() {
                    data.registered_collection_events
                        .insert(ceid, CollectionEventLink::new(collection_event, rptids));
                }
            }
        }
        drop(data);

        self.persist_state();
        self.stream_function_with(2, 36, lrack).map(Some)
    }

    fn on_s02f37(&self, message: &Message) -> Result<Option<StreamFunction>> {
        let function = self.decode(Some(message))?;
        let ceed = field(&function, "CEED").as_bool().unwrap_or(false);
        let ceids = ids(&field(&function, "CEID"));

        let mut erack = ERACK::ACCEPTED;
        {
            let mut data = self.data();
            if ceids.is_empty() {
                for (_, link) in data.registered_collection_events.iter_mut() {
                    link.enabled = ceed;
                }
            } else {
                for ceid in ceids {
                    match data.registered_collection_events.get_mut(&ceid) {
                        Some(link) => link.enabled = ceed,
                        None => erack = ERACK::CEID_UNKNOWN,
                    }
                }
            }
        }

        self.persist_state();
        self.stream_function_with(2, 38, erack).map(Some)
    }

    fn on_s06f15(&self, message: &Message) -> Result<Option<StreamFunction>> {
        let function = self.decode(Some(message))?;
        let ceid_value = function.get();

        let reports = match Id::from_value(&ceid_value) {
            Some(ceid)
                if self
                    .data()
                    .registered_collection_events
                    .get(&ceid)
                    .is_some_and(|link| link.enabled) =>
            {
                self.build_collection_event(&ceid)?
            }
            _ => Vec::new(),
        };

        self.stream_function_with(
            6,
            16,
            vdict! {"DATAID" => 1, "CEID" => ceid_value, "RPT" => reports},
        )
        .map(Some)
    }

    // ---------------------------------------------------------------- alarms

    fn send_alarm_report(&self, alarm: &Alarm, set: bool) -> Result<()> {
        let alcd = if set {
            alarm.code | ALCD::ALARM_SET
        } else {
            alarm.code
        };
        let function = self.stream_function_with(
            5,
            1,
            vdict! {"ALCD" => alcd, "ALID" => &alarm.alid, "ALTX" => alarm.text.as_str()},
        )?;
        self.queue_message(&function)
    }

    /// Set an alarm, reporting it to the host if enabled and triggering its collection event.
    pub fn set_alarm(&self, alid: impl Into<Id>) -> Result<()> {
        self.change_alarm(alid.into(), true)
    }

    /// Clear an alarm, reporting it to the host if enabled and triggering its collection event.
    pub fn clear_alarm(&self, alid: impl Into<Id>) -> Result<()> {
        self.change_alarm(alid.into(), false)
    }

    fn change_alarm(&self, alid: Id, set: bool) -> Result<()> {
        let alarm = self
            .data()
            .alarms
            .get(&alid)
            .cloned()
            .ok_or_else(|| Error::value(format!("Unknown alarm id {alid}")))?;

        if alarm.set == set {
            return Ok(());
        }

        if alarm.enabled {
            self.send_alarm_report(&alarm, set)?;
        }

        if let Some(stored) = self.data().alarms.get_mut(&alid) {
            stored.set = set;
        }

        let ceid = if set { alarm.ce_on } else { alarm.ce_off };
        self.trigger_collection_events(vec![ceid]);
        Ok(())
    }

    fn alarm_info(alarm: &Alarm) -> Value {
        let alcd = alarm.code | if alarm.set { ALCD::ALARM_SET } else { 0 };
        vdict! {"ALCD" => alcd, "ALID" => &alarm.alid, "ALTX" => alarm.text.as_str()}
    }

    fn on_s05f03(&self, message: &Message) -> Result<Option<StreamFunction>> {
        let function = self.decode(Some(message))?;
        let alid = Id::from_value(&field(&function, "ALID"));
        let aled = field(&function, "ALED");

        let result = {
            let mut data = self.data();
            match alid.and_then(|alid| data.alarms.get_mut(&alid)) {
                Some(alarm) => {
                    alarm.enabled = aled == ALED::ENABLE;
                    ACKC5::ACCEPTED
                }
                None => ACKC5::ERROR,
            }
        };

        self.persist_state();
        self.stream_function_with(5, 4, result).map(Some)
    }

    fn on_s05f05(&self, message: &Message) -> Result<Option<StreamFunction>> {
        let requested = ids(&self.decode(Some(message))?.get());
        let data = self.data();

        let alids = if requested.is_empty() {
            data.alarms.keys()
        } else {
            requested
        };
        let result: Vec<Value> = alids
            .iter()
            .filter_map(|alid| data.alarms.get(alid))
            .map(Self::alarm_info)
            .collect();
        drop(data);

        self.stream_function_with(5, 6, result).map(Some)
    }

    fn on_s05f07(&self, _message: &Message) -> Result<Option<StreamFunction>> {
        let result: Vec<Value> = self
            .data()
            .alarms
            .values()
            .filter(|alarm| alarm.enabled)
            .map(Self::alarm_info)
            .collect();

        self.stream_function_with(5, 8, result).map(Some)
    }

    // ---------------------------------------------------------------- remote control

    fn hcack_response(&self, hcack: i64) -> Result<Option<StreamFunction>> {
        self.remote_command_response(&RemoteCommandReply::new(hcack))
    }

    fn remote_command_response(
        &self,
        reply: &RemoteCommandReply,
    ) -> Result<Option<StreamFunction>> {
        let params: Vec<Value> = reply
            .parameters
            .iter()
            .map(|(name, cpack)| vdict! {"CPNAME" => name.as_str(), "CPACK" => *cpack})
            .collect();
        self.stream_function_with(2, 42, vdict! {"HCACK" => reply.hcack, "PARAMS" => params})
            .map(Some)
    }

    fn on_s02f41(&self, message: &Message) -> Result<Option<StreamFunction>> {
        let function = self.decode(Some(message))?;
        let rcmd = Id::from_value(&field(&function, "RCMD"))
            .ok_or_else(|| Error::value("invalid RCMD"))?;
        let rcmd_name = rcmd.to_string();

        let Some(remote_command) = self.data().remote_commands.get(&rcmd).cloned() else {
            log::info!("remote command {rcmd_name} not registered");
            return self.hcack_response(HCACK::INVALID_COMMAND);
        };

        let callback = self
            .rcmd_callbacks
            .lock()
            .expect("callback lock")
            .get(&rcmd_name)
            .cloned();
        let Some(callback) = callback else {
            if rcmd == RemoteCommandId::Start.into() || rcmd == RemoteCommandId::Stop.into() {
                log::warn!(
                    "remote command {rcmd_name} not implemented, this is required for GEM compliance"
                );
            } else {
                log::warn!("callback for remote command {rcmd_name} not available");
            }
            return self.hcack_response(HCACK::INVALID_COMMAND);
        };

        let mut params = Vec::new();
        if let Some(param_list) = function.field("PARAMS") {
            for param in param_list.children() {
                let name = var_field(param, "CPNAME");
                let name = name
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| name.to_string());
                if !remote_command.params.contains(&name) {
                    log::warn!("parameter {name} for remote command {rcmd} not available");
                    let reply = RemoteCommandReply::new(HCACK::PARAMETER_INVALID)
                        .with_parameter_error(name, CPACK::PARAMETER_UNKNOWN);
                    return self.remote_command_response(&reply);
                }
                params.push((name, var_field(param, "CPVAL")));
            }
        }

        let reply = call_guarded("remote command", || callback(self, &params))
            .unwrap_or_else(|| RemoteCommandReply::new(HCACK::CANT_PERFORM_NOW));

        if let Some(response) = self.remote_command_response(&reply)? {
            self.send_response(&response, message.header.system());
        }

        if reply.hcack == HCACK::ACK {
            self.trigger_collection_events(vec![remote_command.ce_finished]);
        }
        Ok(None)
    }
}

// ---------------------------------------------------------------- spool

impl GemEquipmentHandler {
    /// Store queued alarm reports and collection events in a file, so they survive restarts.
    ///
    /// Messages for the host (S5F1 alarm reports and S6F11 collection events) are always sent in
    /// order by a single thread and stay queued until the host replied, also while the host is
    /// not connected. With a spool file the queue is also written to disk; messages already in
    /// the file are loaded and sent before newer ones. Returns the number of loaded messages.
    pub fn enable_spool(&self, path: impl AsRef<std::path::Path>) -> Result<usize> {
        let loaded = self
            .spool
            .lock()
            .expect("spool lock")
            .open_file(path.as_ref())
            .map_err(|err| Error::Connection(format!("failed to open spool file: {err}")))?;
        if loaded > 0 {
            log::info!("loaded {loaded} spooled messages");
            self.start_spool_worker();
        }
        Ok(loaded)
    }

    /// Stop writing queued messages to the spool file.
    pub fn disable_spool(&self) {
        self.spool.lock().expect("spool lock").close_file();
    }

    /// Maximum number of queued messages (default 10000), the oldest message is discarded when
    /// the queue is full.
    pub fn set_spool_max_entries(&self, max_entries: usize) {
        self.spool
            .lock()
            .expect("spool lock")
            .set_max_entries(max_entries);
    }

    /// Send queued messages automatically when communication was re-established (default).
    ///
    /// When disabled, messages queued while not communicating are held until the host requests
    /// them with S6F23 (GEM spooling); newer messages are queued behind them.
    pub fn set_spool_auto_transmit(&self, auto_transmit: bool) {
        self.spool.lock().expect("spool lock").auto_transmit = auto_transmit;
        self.spool_condition.notify_all();
    }

    /// Number of messages waiting to be sent.
    pub fn spool_len(&self) -> usize {
        self.spool.lock().expect("spool lock").len()
    }

    /// Discard all queued messages.
    pub fn purge_spool(&self) {
        self.spool.lock().expect("spool lock").purge();
    }

    /// Queue a message for the host, it is sent after all previously queued ones.
    fn queue_message(&self, function: &StreamFunction) -> Result<()> {
        let entry = SpoolEntry {
            stream: function.stream(),
            function: function.function(),
            data: function.encode()?,
        };
        let communicating = self.is_communicating();
        {
            let mut spool = self.spool.lock().expect("spool lock");
            if !communicating {
                spool.active = true;
            }
            spool.push(entry);
        }
        self.start_spool_worker();
        self.spool_condition.notify_all();
        Ok(())
    }

    fn is_communicating(&self) -> bool {
        self.communication_state().current() == CommunicationState::Communicating
    }

    fn start_spool_worker(&self) {
        {
            let mut spool = self.spool.lock().expect("spool lock");
            if spool.worker_running {
                return;
            }
            spool.worker_running = true;
        }

        let weak = self.weak.clone();
        let spawned = std::thread::Builder::new()
            .name(self.settings().generate_thread_name("spool"))
            .spawn(move || Self::spool_worker(&weak));
        if let Err(err) = spawned {
            self.spool.lock().expect("spool lock").worker_running = false;
            log::error!("failed to start spool thread: {err}");
        }
    }

    fn spool_worker(weak: &Weak<GemEquipmentHandler>) {
        loop {
            let Some(handler) = weak.upgrade() else {
                return;
            };
            if !handler.spool_send_next() {
                let spool = handler.spool.lock().expect("spool lock");
                // wake up regularly to notice the handler was dropped
                let _ = handler
                    .spool_condition
                    .wait_timeout(spool, Duration::from_millis(500));
            }
        }
    }

    /// Send the next queued message. Returns false if nothing could be sent.
    fn spool_send_next(&self) -> bool {
        let communicating = self.is_communicating();
        let entry = {
            let spool = self.spool.lock().expect("spool lock");
            if !communicating || !spool.may_send() {
                return false;
            }
            spool.front().cloned()
        };
        let Some(entry) = entry else {
            return false;
        };

        let function = match self.spool_entry_function(&entry) {
            Ok(function) => function,
            Err(err) => {
                log::error!(
                    "discarding queued S{}F{}: {err}",
                    entry.stream,
                    entry.function
                );
                self.spool.lock().expect("spool lock").pop_delivered();
                return true;
            }
        };

        let connection = self.connection_number();
        match self.send_and_waitfor_response(&function) {
            Some(reply) => {
                self.log_spool_reply(&function, &reply);
                self.spool.lock().expect("spool lock").pop_delivered();
                true
            }
            None => {
                // not delivered: connection lost or no reply within T3. The message stays
                // queued and is sent again once communication was re-established.
                // Only a missing reply on the same connection is a communication failure; if the
                // connection was closed meanwhile, communication may already be re-established.
                if self.connection_number() == connection && self.is_communicating() {
                    log::warn!("no reply to S{}F{}", entry.stream, entry.function);
                    self.communication_failure();
                }
                self.spool.lock().expect("spool lock").active = true;
                false
            }
        }
    }

    fn spool_entry_function(&self, entry: &SpoolEntry) -> Result<StreamFunction> {
        let def = self
            .settings()
            .streams_functions()
            .function(entry.stream, entry.function)
            .ok_or_else(|| {
                Error::value(format!(
                    "unknown function S{}F{}",
                    entry.stream, entry.function
                ))
            })?;
        let mut function = def.create();
        function.decode(&entry.data)?;
        Ok(function)
    }

    fn log_spool_reply(&self, function: &StreamFunction, reply: &Message) {
        let (stream, reply_function) = (reply.header.stream(), reply.header.function());
        if reply_function == 0 {
            log::warn!(
                "host aborted S{}F{}",
                function.stream(),
                function.function()
            );
            return;
        }
        let ack_field = match (stream, reply_function) {
            (5, 2) => "ACKC5",
            (6, 12) => "ACKC6",
            _ => return,
        };
        if let Ok(decoded) = self.decode(Some(reply)) {
            let ack = decoded.get();
            let ack = decoded.field(ack_field).map(|v| v.get()).unwrap_or(ack);
            if ack != 0 {
                log::warn!(
                    "host rejected S{}F{} with {ack_field} {ack}",
                    function.stream(),
                    function.function()
                );
            }
        }
    }

    fn on_s06f23(&self, message: &Message) -> Result<Option<StreamFunction>> {
        let function = self.decode(Some(message))?;
        let rsdc = function.get();
        let rsda = {
            let mut spool = self.spool.lock().expect("spool lock");
            if spool.len() == 0 {
                RSDA::DENIED_NO_DATA
            } else if rsdc == RSDC::PURGE {
                log::info!("host purged {} spooled messages", spool.len());
                spool.purge();
                RSDA::ACK
            } else if rsdc == RSDC::TRANSMIT {
                spool.transmit_requested = true;
                RSDA::ACK
            } else {
                RSDA::DENIED_BUSY
            }
        };
        self.spool_condition.notify_all();
        self.stream_function_with(6, 24, rsda).map(Some)
    }
}

// ---------------------------------------------------------------- clock

/// Parse a SECS time string (`TIME`): 12 characters `YYMMDDhhmmss`, 16 characters
/// `YYYYMMDDhhmmsscc` or extended ISO 8601 (`2024-05-01T12:30:00+08:00`).
pub fn parse_secs_time(text: &str) -> Option<chrono::DateTime<chrono::Local>> {
    use chrono::TimeZone;

    let text = text.trim();
    let naive = match text.len() {
        12 if text.bytes().all(|b| b.is_ascii_digit()) => {
            chrono::NaiveDateTime::parse_from_str(text, "%y%m%d%H%M%S").ok()?
        }
        16 if text.bytes().all(|b| b.is_ascii_digit()) => {
            let base = chrono::NaiveDateTime::parse_from_str(&text[..14], "%Y%m%d%H%M%S").ok()?;
            let centiseconds: i64 = text[14..].parse().ok()?;
            base + chrono::TimeDelta::milliseconds(centiseconds * 10)
        }
        _ => {
            return chrono::DateTime::parse_from_rfc3339(text)
                .ok()
                .map(|time| time.with_timezone(&chrono::Local));
        }
    };
    chrono::Local.from_local_datetime(&naive).earliest()
}

impl GemEquipmentHandler {
    /// Current time of the equipment clock (system time, adjusted by S2F31 if no time set
    /// callback is registered).
    pub fn clock(&self) -> chrono::DateTime<chrono::Local> {
        chrono::Local::now() + *self.clock_offset.lock().expect("clock lock")
    }

    /// Register a callback for S2F31 (date and time set).
    ///
    /// The callback sets the system clock (or the oven controller's clock) and returns `true` if
    /// successful. Without callback the time is kept as an offset to the system time, used for
    /// the clock status variable and S2F18.
    pub fn set_time_set_callback(
        &self,
        callback: impl Fn(&GemEquipmentHandler, chrono::DateTime<chrono::Local>) -> bool
            + Send
            + Sync
            + 'static,
    ) {
        *self.time_set_callback.lock().expect("callback lock") = Some(Arc::new(callback));
    }

    fn on_s02f17(&self, _message: &Message) -> Result<Option<StreamFunction>> {
        self.stream_function_with(2, 18, self.get_clock()).map(Some)
    }

    fn on_s02f31(&self, message: &Message) -> Result<Option<StreamFunction>> {
        let function = self.decode(Some(message))?;
        let text = function.get();
        let text = text.as_str().unwrap_or_default().to_string();

        let tiack = match parse_secs_time(&text) {
            None => {
                log::warn!("invalid time {text:?} in S2F31");
                TIACK::NOT_DONE
            }
            Some(time) => {
                let callback = self
                    .time_set_callback
                    .lock()
                    .expect("callback lock")
                    .clone();
                let success = match callback {
                    Some(callback) => {
                        call_guarded("time set", || callback(self, time)).unwrap_or(false)
                    }
                    None => {
                        *self.clock_offset.lock().expect("clock lock") =
                            time.signed_duration_since(chrono::Local::now());
                        true
                    }
                };
                if success {
                    log::info!("clock set to {time}");
                    TIACK::OK
                } else {
                    TIACK::NOT_DONE
                }
            }
        };
        self.stream_function_with(2, 32, tiack).map(Some)
    }
}

// ---------------------------------------------------------------- process programs

impl GemEquipmentHandler {
    /// Set the storage used to answer the host's process program requests (stream 7).
    ///
    /// Without storage the equipment reports no programs and denies all requests.
    pub fn set_process_program_store(&self, store: Arc<dyn ProcessProgramStore>) {
        *self.process_programs.lock().expect("process program lock") = Some(store);
    }

    fn process_program_store(&self) -> Option<Arc<dyn ProcessProgramStore>> {
        self.process_programs
            .lock()
            .expect("process program lock")
            .clone()
    }

    fn ppid_text(value: &Value) -> String {
        match value {
            Value::Str(text) => text.clone(),
            Value::Bytes(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            Value::Var(var) => Self::ppid_text(&var.get()),
            other => other.to_string(),
        }
    }

    fn on_s07f01(&self, message: &Message) -> Result<Option<StreamFunction>> {
        let function = self.decode(Some(message))?;
        let ppid = Self::ppid_text(&field(&function, "PPID"));
        let length = field(&function, "LENGTH")
            .as_int()
            .and_then(|l| u64::try_from(l).ok())
            .unwrap_or(0);
        let ppgnt = match self.process_program_store() {
            Some(store) => call_guarded("process program grant", || store.grant(&ppid, length))
                .unwrap_or(PPGNT::BUSY),
            None => PPGNT::WILL_NOT_ACCEPT,
        };
        self.stream_function_with(7, 2, ppgnt).map(Some)
    }

    fn on_s07f03(&self, message: &Message) -> Result<Option<StreamFunction>> {
        let function = self.decode(Some(message))?;
        let ppid = Self::ppid_text(&field(&function, "PPID"));
        let body = function
            .field("PPBODY")
            .map(|body| match body.resolved() {
                // keep binary bodies as bytes, even if they are a single byte
                Variable::Binary(binary) => Value::Bytes(binary.bytes().to_vec()),
                other => other.get(),
            })
            .unwrap_or_default();
        let ackc7 = match self.process_program_store() {
            Some(store) => call_guarded("process program store", || store.store(&ppid, &body))
                .unwrap_or(ACKC7::NO_PERMISSION),
            None => ACKC7::NO_PERMISSION,
        };
        if ackc7 == ACKC7::ACCEPTED {
            log::info!("process program {ppid} received");
        }
        self.stream_function_with(7, 4, ackc7).map(Some)
    }

    fn on_s07f05(&self, message: &Message) -> Result<Option<StreamFunction>> {
        let function = self.decode(Some(message))?;
        let ppid = Self::ppid_text(&function.get());
        let body = self
            .process_program_store()
            .and_then(|store| call_guarded("process program get", || store.get(&ppid)).flatten());

        match body {
            Some(body) => self
                .stream_function_with(
                    7,
                    6,
                    vdict! {"PPID" => ppid.as_str(), "PPBODY" => ppbody_value(body)},
                )
                .map(Some),
            None => {
                // denied: zero length list
                log::info!("process program {ppid} not available");
                let def = crate::secs::FunctionDef::from_sfdl(7, 6, "< L >")?;
                Arc::new(def).create_with(Value::List(Vec::new())).map(Some)
            }
        }
    }

    fn on_s07f17(&self, message: &Message) -> Result<Option<StreamFunction>> {
        let function = self.decode(Some(message))?;
        let ppids: Vec<String> = function
            .children()
            .map(|ppid| Self::ppid_text(&ppid.get()))
            .collect();
        let ackc7 = match self.process_program_store() {
            Some(store) => call_guarded("process program delete", || store.delete(&ppids))
                .unwrap_or(ACKC7::NO_PERMISSION),
            None => ACKC7::NO_PERMISSION,
        };
        self.stream_function_with(7, 18, ackc7).map(Some)
    }

    fn on_s07f19(&self, _message: &Message) -> Result<Option<StreamFunction>> {
        let ppids: Vec<Value> = self
            .process_program_store()
            .and_then(|store| call_guarded("process program list", || store.list()))
            .unwrap_or_default()
            .into_iter()
            .map(Value::Str)
            .collect();
        self.stream_function_with(7, 20, ppids).map(Some)
    }
}

// ---------------------------------------------------------------- persistence

impl GemEquipmentHandler {
    /// Keep the configuration made by the host in a file, so it is restored after a restart.
    ///
    /// Saved are report definitions (S2F33), collection event links (S2F35) and their enable
    /// state (S2F37), alarm enable states (S5F3) and equipment constant values (S2F15). The file
    /// is written whenever the host changes the configuration.
    ///
    /// Call this after adding the status variables, data values, collection events, alarms and
    /// equipment constants: entries of the file referring to unknown ids are skipped. Returns
    /// `true` if an existing file was loaded.
    pub fn enable_persistence(&self, path: impl AsRef<std::path::Path>) -> Result<bool> {
        let path = path.as_ref().to_path_buf();
        let loaded = match PersistentState::load(&path)? {
            Some(state) => {
                self.apply_state(state);
                true
            }
            None => false,
        };
        *self.state_file.lock().expect("state file lock") = Some(path);
        self.save_state()?;
        Ok(loaded)
    }

    /// Write the state file now (see [`enable_persistence`](Self::enable_persistence)).
    pub fn save_state(&self) -> Result<()> {
        let Some(path) = self.state_file.lock().expect("state file lock").clone() else {
            return Ok(());
        };
        self.collect_state()
            .save(&path)
            .map_err(|err| Error::value(format!("failed to write {}: {err}", path.display())))
    }

    fn persist_state(&self) {
        if let Err(err) = self.save_state() {
            log::error!("{err}");
        }
    }

    fn collect_state(&self) -> PersistentState {
        let data = self.data();
        PersistentState {
            reports: data
                .registered_reports
                .values()
                .map(|report| (report.rptid.clone(), report.vars.clone()))
                .collect(),
            links: data
                .registered_collection_events
                .values()
                .map(|link| {
                    (
                        link.collection_event.ceid.clone(),
                        link.reports.clone(),
                        link.enabled,
                    )
                })
                .collect(),
            alarms: data
                .alarms
                .values()
                .map(|alarm| (alarm.alid.clone(), alarm.enabled))
                .collect(),
            equipment_constants: data
                .equipment_constants
                .values()
                .map(|constant| (constant.ecid.clone(), constant.value.clone()))
                .collect(),
        }
    }

    fn apply_state(&self, state: PersistentState) {
        let mut constants = Vec::new();
        {
            let mut data = self.data();
            for (rptid, vids) in state.reports {
                let unknown = vids.iter().find(|vid| {
                    !data.status_variables.contains_key(vid) && !data.data_values.contains_key(vid)
                });
                match unknown {
                    Some(vid) => log::warn!("not restoring report {rptid}: unknown variable {vid}"),
                    None => data
                        .registered_reports
                        .insert(rptid.clone(), CollectionEventReport::new(rptid, vids)),
                }
            }
            for (ceid, rptids, enabled) in state.links {
                let Some(collection_event) = data.collection_events.get(&ceid).cloned() else {
                    log::warn!("not restoring link of unknown collection event {ceid}");
                    continue;
                };
                if let Some(rptid) = rptids
                    .iter()
                    .find(|rptid| !data.registered_reports.contains_key(rptid))
                {
                    log::warn!(
                        "not restoring link of collection event {ceid}: unknown report {rptid}"
                    );
                    continue;
                }
                let mut link = CollectionEventLink::new(collection_event, rptids);
                link.enabled = enabled;
                data.registered_collection_events.insert(ceid, link);
            }
            for (alid, enabled) in state.alarms {
                match data.alarms.get_mut(&alid) {
                    Some(alarm) => alarm.enabled = enabled,
                    None => log::warn!("not restoring unknown alarm {alid}"),
                }
            }
            for (ecid, value) in state.equipment_constants {
                match data.equipment_constants.get(&ecid) {
                    Some(constant) => constants.push((constant.clone(), value)),
                    None => log::warn!("not restoring unknown equipment constant {ecid}"),
                }
            }
        }
        // outside the data lock, the update callback may access the handler
        for (constant, value) in constants {
            if constant.value != value {
                self.set_ec_value(&constant, value);
            }
        }
    }
}
