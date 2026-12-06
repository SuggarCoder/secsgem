//! GEM host handler.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Deref;
use std::sync::{Arc, Mutex, Weak};

use super::GemHandler;
use crate::common::{EventData, Message, Settings};
use crate::secs::data_items::{ACKC10, ACKC5, ALED};
use crate::secs::{Id, StreamFunction, Value};
use crate::{vdict, vlist, Error, Result};

/// Callback for a received alarm (handler, ALID, ALCD, ALTX), returning the ACKC5.
pub type AlarmCallback = Arc<dyn Fn(&GemHostHandler, &Value, &Value, &Value) -> i64 + Send + Sync>;

/// Callback for a received terminal message (handler, TID, TEXT), returning the ACKC10.
pub type TerminalCallback = Arc<dyn Fn(&GemHostHandler, &Value, &Value) -> i64 + Send + Sync>;

/// GEM host handler.
///
/// Fires the events `alarm_received` (fields `code`, `alid`, `text`), `collection_event_received`
/// (fields `ceid`, `rptid`, `values`) and `terminal_received` (fields `text`, `terminal`).
pub struct GemHostHandler {
    gem: Arc<GemHandler>,
    weak: Weak<GemHostHandler>,
    report_subscriptions: Mutex<BTreeMap<Id, Vec<Value>>>,
    alarm_callback: Mutex<Option<AlarmCallback>>,
    terminal_callback: Mutex<Option<TerminalCallback>>,
}

impl fmt::Debug for GemHostHandler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GemHostHandler {:?}", self.gem.serialize_data())
    }
}

impl Deref for GemHostHandler {
    type Target = GemHandler;

    fn deref(&self) -> &Self::Target {
        &self.gem
    }
}

impl GemHostHandler {
    /// Create a host handler.
    pub fn new(settings: Arc<dyn Settings>) -> Arc<Self> {
        let handler = Arc::new_cyclic(|weak| Self {
            gem: GemHandler::new(settings, true),
            weak: weak.clone(),
            report_subscriptions: Mutex::new(BTreeMap::new()),
            alarm_callback: Mutex::new(None),
            terminal_callback: Mutex::new(None),
        });

        let weak = handler.weak.clone();
        handler
            .gem
            .secs()
            .register_default(5, 1, move |_, message| match weak.upgrade() {
                Some(handler) => handler.on_s05f01(message).map(Some),
                None => Ok(None),
            });
        let weak = handler.weak.clone();
        handler
            .gem
            .secs()
            .register_default(6, 11, move |_, message| match weak.upgrade() {
                Some(handler) => handler.on_s06f11(message).map(Some),
                None => Ok(None),
            });
        let weak = handler.weak.clone();
        handler
            .gem
            .secs()
            .register_default(10, 1, move |_, message| match weak.upgrade() {
                Some(handler) => handler.on_s10f01(message).map(Some),
                None => Ok(None),
            });

        handler
    }

    /// The GEM handler.
    pub fn gem(&self) -> &Arc<GemHandler> {
        &self.gem
    }

    /// Subscribed reports (report id → data value ids).
    pub fn report_subscriptions(&self) -> BTreeMap<Id, Vec<Value>> {
        self.report_subscriptions
            .lock()
            .expect("subscription lock")
            .clone()
    }

    /// Set the callback for received alarms (default: accept).
    pub fn set_alarm_callback(
        &self,
        callback: impl Fn(&GemHostHandler, &Value, &Value, &Value) -> i64 + Send + Sync + 'static,
    ) {
        *self.alarm_callback.lock().expect("callback lock") = Some(Arc::new(callback));
    }

    /// Set the callback for received terminal messages (default: accept).
    pub fn set_terminal_callback(
        &self,
        callback: impl Fn(&GemHostHandler, &Value, &Value) -> i64 + Send + Sync + 'static,
    ) {
        *self.terminal_callback.lock().expect("callback lock") = Some(Arc::new(callback));
    }

    /// Clear all collection events and reports on the equipment.
    pub fn clear_collection_events(&self) -> Result<()> {
        log::info!("Clearing collection events");
        self.report_subscriptions
            .lock()
            .expect("subscription lock")
            .clear();
        self.disable_ceids()?;
        self.disable_ceid_reports()?;
        Ok(())
    }

    /// Subscribe a collection event with a report of data values.
    ///
    /// If no report id is given, one is generated.
    pub fn subscribe_collection_event(
        &self,
        ceid: impl Into<Value>,
        dvs: Vec<Value>,
        report_id: Option<Value>,
    ) -> Result<()> {
        let ceid = ceid.into();
        log::info!("Subscribing to collection event {ceid}");

        let report_id = report_id.unwrap_or_else(|| Value::from(self.gem.next_report_id()));
        let report_key =
            Id::from_value(&report_id).ok_or_else(|| Error::value("invalid report id"))?;
        self.report_subscriptions
            .lock()
            .expect("subscription lock")
            .insert(report_key, dvs.clone());

        self.send_and_waitfor_response(&self.stream_function_with(
            2,
            33,
            vdict! {"DATAID" => 0, "DATA" => vlist![vdict! {"RPTID" => report_id.clone(), "VID" => dvs}]},
        )?);

        self.send_and_waitfor_response(&self.stream_function_with(
            2,
            35,
            vdict! {"DATAID" => 0, "DATA" => vlist![vdict! {"CEID" => ceid.clone(), "RPTID" => vlist![report_id]}]},
        )?);

        self.send_and_waitfor_response(&self.stream_function_with(
            2,
            37,
            vdict! {"CEED" => true, "CEID" => vlist![ceid]},
        )?);

        Ok(())
    }

    /// Send a remote command with parameters (name, value pairs).
    pub fn send_remote_command(
        &self,
        rcmd: impl Into<Value>,
        params: Vec<(Value, Value)>,
    ) -> Result<StreamFunction> {
        let rcmd = rcmd.into();
        log::info!("Send RCMD {rcmd}");

        let params: Vec<Value> = params
            .into_iter()
            .map(|(name, value)| vdict! {"CPNAME" => name, "CPVAL" => value})
            .collect();

        self.request(&self.stream_function_with(
            2,
            41,
            vdict! {"RCMD" => rcmd, "PARAMS" => params},
        )?)
    }

    /// Delete process programs (all if empty). Returns the ACKC7.
    pub fn delete_process_programs(&self, ppids: Vec<Value>) -> Result<Value> {
        log::info!("Delete process programs {}", Value::List(ppids.clone()));
        Ok(self
            .request(&self.stream_function_with(7, 17, ppids)?)?
            .get())
    }

    /// Get the list of process programs.
    pub fn get_process_program_list(&self) -> Result<Value> {
        log::info!("Get process program list");
        Ok(self.request(&self.stream_function(7, 19)?)?.get())
    }

    /// Request the equipment's date and time (S2F17). Returns the TIME.
    pub fn get_date_time(&self) -> Result<Value> {
        log::info!("Get date and time");
        Ok(self.request(&self.stream_function(2, 17)?)?.get())
    }

    /// Set the equipment's date and time (S2F31) to the host's current time
    /// (`YYYYMMDDhhmmsscc`). Returns the TIACK.
    pub fn synchronize_date_time(&self) -> Result<Value> {
        self.set_date_time(&chrono::Local::now().format("%Y%m%d%H%M%S00").to_string())
    }

    /// Set the equipment's date and time (S2F31). Returns the TIACK.
    pub fn set_date_time(&self, time: &str) -> Result<Value> {
        log::info!("Set date and time {time}");
        Ok(self
            .request(&self.stream_function_with(2, 31, time)?)?
            .get())
    }

    /// Request the equipment to go online (S1F17). Returns the ONLACK.
    pub fn go_online(&self) -> Result<Value> {
        log::info!("Go online");
        Ok(self.request(&self.stream_function(1, 17)?)?.get())
    }

    /// Request the equipment to go offline (S1F15). Returns the OFLACK.
    pub fn go_offline(&self) -> Result<Value> {
        log::info!("Go offline");
        Ok(self.request(&self.stream_function(1, 15)?)?.get())
    }

    /// Enable an alarm. Returns the ACKC5.
    pub fn enable_alarm(&self, alid: impl Into<Value>) -> Result<Value> {
        let alid = alid.into();
        log::info!("Enable alarm {alid}");
        Ok(self
            .request(&self.stream_function_with(
                5,
                3,
                vdict! {"ALED" => ALED::ENABLE, "ALID" => alid},
            )?)?
            .get())
    }

    /// Disable an alarm. Returns the ACKC5.
    pub fn disable_alarm(&self, alid: impl Into<Value>) -> Result<Value> {
        let alid = alid.into();
        log::info!("Disable alarm {alid}");
        Ok(self
            .request(&self.stream_function_with(
                5,
                3,
                vdict! {"ALED" => ALED::DISABLE, "ALID" => alid},
            )?)?
            .get())
    }

    /// List alarms (all if empty).
    pub fn list_alarms(&self, alids: Vec<Value>) -> Result<Value> {
        if alids.is_empty() {
            log::info!("List all alarms");
        } else {
            log::info!("List alarms {}", Value::List(alids.clone()));
        }
        Ok(self
            .request(&self.stream_function_with(5, 5, alids)?)?
            .get())
    }

    /// List enabled alarms.
    pub fn list_enabled_alarms(&self) -> Result<Value> {
        log::info!("List all enabled alarms");
        Ok(self.request(&self.stream_function(5, 7)?)?.get())
    }

    fn field(function: &StreamFunction, name: &str) -> Value {
        function.field(name).map(|v| v.get()).unwrap_or(Value::None)
    }

    fn on_s05f01(&self, message: &Message) -> Result<StreamFunction> {
        let s5f1 = self.decode(Some(message))?;
        let alid = Self::field(&s5f1, "ALID");
        let alcd = Self::field(&s5f1, "ALCD");
        let altx = Self::field(&s5f1, "ALTX");

        let callback = self.alarm_callback.lock().expect("callback lock").clone();
        let result = match callback {
            Some(callback) => callback(self, &alid, &alcd, &altx),
            None => ACKC5::ACCEPTED,
        };

        self.events().fire(
            "alarm_received",
            EventData::new()
                .with("code", alcd)
                .with("alid", alid)
                .with("text", altx),
        );

        self.stream_function_with(5, 2, result)
    }

    fn on_s06f11(&self, message: &Message) -> Result<StreamFunction> {
        let function = self.decode(Some(message))?;
        let ceid = Self::field(&function, "CEID");

        if let Some(reports) = function.field("RPT") {
            for report in reports.children() {
                let rptid = report
                    .field("RPTID")
                    .map(|v| v.get())
                    .unwrap_or(Value::None);
                let report_values = report.field("V").map(|v| v.get()).unwrap_or(Value::None);

                let dvs = Id::from_value(&rptid)
                    .and_then(|id| {
                        self.report_subscriptions
                            .lock()
                            .expect("subscription lock")
                            .get(&id)
                            .cloned()
                    })
                    .ok_or_else(|| Error::key(format!("unknown report {rptid}")))?;

                let values: Vec<Value> = dvs
                    .iter()
                    .enumerate()
                    .map(|(index, dvid)| {
                        vdict! {"dvid" => dvid.clone(), "value" => report_values.at(index).cloned().unwrap_or(Value::None)}
                    })
                    .collect();

                self.events().fire(
                    "collection_event_received",
                    EventData::new()
                        .with("ceid", ceid.clone())
                        .with("rptid", rptid)
                        .with("values", values),
                );
            }
        }

        self.stream_function_with(6, 12, 0)
    }

    fn on_s10f01(&self, message: &Message) -> Result<StreamFunction> {
        let s10f1 = self.decode(Some(message))?;
        let tid = Self::field(&s10f1, "TID");
        let text = Self::field(&s10f1, "TEXT");

        let callback = self
            .terminal_callback
            .lock()
            .expect("callback lock")
            .clone();
        let result = match callback {
            Some(callback) => callback(self, &tid, &text),
            None => ACKC10::ACCEPTED,
        };

        self.events().fire(
            "terminal_received",
            EventData::new().with("text", text).with("terminal", tid),
        );

        self.stream_function_with(10, 2, result)
    }
}
