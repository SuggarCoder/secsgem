//! Equipment state configured by the host, saved to a JSON file.

use std::fs;
use std::io::Write;
use std::path::Path;

use serde_json::{json, Map, Value as Json};

use crate::secs::{Id, Value};

/// Version of the state file format.
pub(crate) const STATE_VERSION: i64 = 1;

/// State configured by the host.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct PersistentState {
    /// report definitions (S2F33): report id, variable ids
    pub(crate) reports: Vec<(Id, Vec<Id>)>,
    /// collection event links (S2F35) and enable state (S2F37): event id, report ids, enabled
    pub(crate) links: Vec<(Id, Vec<Id>, bool)>,
    /// alarm enable state (S5F3)
    pub(crate) alarms: Vec<(Id, bool)>,
    /// equipment constant values (S2F15)
    pub(crate) equipment_constants: Vec<(Id, Value)>,
}

fn id_to_json(id: &Id) -> Json {
    match id {
        Id::Int(i) => i64::try_from(*i).map_or_else(|_| json!(i.to_string()), |i| json!(i)),
        Id::Str(s) => json!({ "str": s }),
    }
}

fn id_from_json(json: &Json) -> Option<Id> {
    match json {
        Json::Number(n) => n.as_i64().map(Id::from),
        // large numbers are stored as text
        Json::String(s) => s.parse::<i128>().ok().map(Id::Int),
        Json::Object(map) => map.get("str")?.as_str().map(Id::from),
        _ => None,
    }
}

fn ids_to_json(ids: &[Id]) -> Json {
    Json::Array(ids.iter().map(id_to_json).collect())
}

fn ids_from_json(json: Option<&Json>) -> Option<Vec<Id>> {
    json?.as_array()?.iter().map(id_from_json).collect()
}

fn value_to_json(value: &Value) -> Json {
    match value {
        Value::None => Json::Null,
        Value::Bool(b) => json!(b),
        Value::Int(i) => i64::try_from(*i)
            .map(|i| json!(i))
            .or_else(|_| u64::try_from(*i).map(|i| json!(i)))
            .unwrap_or_else(|_| json!({ "int": i.to_string() })),
        Value::Float(f) => json!(f),
        Value::Str(s) => json!(s),
        Value::Bytes(b) => json!({ "bytes": b }),
        Value::List(items) => Json::Array(items.iter().map(value_to_json).collect()),
        Value::Dict(items) => json!({
            "dict": items
                .iter()
                .map(|(key, value)| json!([key, value_to_json(value)]))
                .collect::<Vec<_>>()
        }),
        Value::Var(var) => value_to_json(&var.get()),
    }
}

fn value_from_json(json: &Json) -> Option<Value> {
    Some(match json {
        Json::Null => Value::None,
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => match (n.as_i64(), n.as_u64()) {
            (Some(i), _) => Value::Int(i128::from(i)),
            (None, Some(u)) => Value::Int(i128::from(u)),
            _ => Value::Float(n.as_f64()?),
        },
        Json::String(s) => Value::Str(s.clone()),
        Json::Array(items) => Value::List(
            items
                .iter()
                .map(value_from_json)
                .collect::<Option<Vec<_>>>()?,
        ),
        Json::Object(map) => {
            if let Some(items) = map.get("dict") {
                Value::Dict(
                    items
                        .as_array()?
                        .iter()
                        .map(|item| {
                            let pair = item.as_array()?;
                            Some((
                                pair.first()?.as_str()?.to_string(),
                                value_from_json(pair.get(1)?)?,
                            ))
                        })
                        .collect::<Option<Vec<_>>>()?,
                )
            } else if let Some(bytes) = map.get("bytes") {
                Value::Bytes(
                    bytes
                        .as_array()?
                        .iter()
                        .map(|b| b.as_u64().and_then(|b| u8::try_from(b).ok()))
                        .collect::<Option<Vec<u8>>>()?,
                )
            } else {
                Value::Int(map.get("int")?.as_str()?.parse().ok()?)
            }
        }
    })
}

impl PersistentState {
    pub(crate) fn to_json(&self) -> Json {
        let reports: Vec<Json> = self
            .reports
            .iter()
            .map(|(rptid, vids)| json!({"rptid": id_to_json(rptid), "vids": ids_to_json(vids)}))
            .collect();
        let links: Vec<Json> = self
            .links
            .iter()
            .map(|(ceid, rptids, enabled)| {
                json!({"ceid": id_to_json(ceid), "rptids": ids_to_json(rptids), "enabled": enabled})
            })
            .collect();
        let alarms: Vec<Json> = self
            .alarms
            .iter()
            .map(|(alid, enabled)| json!({"alid": id_to_json(alid), "enabled": enabled}))
            .collect();
        let constants: Vec<Json> = self
            .equipment_constants
            .iter()
            .map(|(ecid, value)| json!({"ecid": id_to_json(ecid), "value": value_to_json(value)}))
            .collect();

        let mut map = Map::new();
        map.insert("version".into(), json!(STATE_VERSION));
        map.insert("reports".into(), Json::Array(reports));
        map.insert("links".into(), Json::Array(links));
        map.insert("alarms".into(), Json::Array(alarms));
        map.insert("equipment_constants".into(), Json::Array(constants));
        Json::Object(map)
    }

    /// Parse a state file. Entries that can't be read are skipped with a warning.
    pub(crate) fn from_json(json: &Json) -> crate::Result<Self> {
        let version = json.get("version").and_then(Json::as_i64).unwrap_or(0);
        if version != STATE_VERSION {
            return Err(crate::Error::value(format!(
                "unsupported state file version {version}"
            )));
        }

        let entries = |name: &str| -> Vec<Json> {
            json.get(name)
                .and_then(Json::as_array)
                .cloned()
                .unwrap_or_default()
        };
        let mut state = Self::default();

        for entry in entries("reports") {
            match (
                entry.get("rptid").and_then(id_from_json),
                ids_from_json(entry.get("vids")),
            ) {
                (Some(rptid), Some(vids)) => state.reports.push((rptid, vids)),
                _ => log::warn!("ignoring invalid report in state file: {entry}"),
            }
        }
        for entry in entries("links") {
            match (
                entry.get("ceid").and_then(id_from_json),
                ids_from_json(entry.get("rptids")),
            ) {
                (Some(ceid), Some(rptids)) => {
                    let enabled = entry
                        .get("enabled")
                        .and_then(Json::as_bool)
                        .unwrap_or(false);
                    state.links.push((ceid, rptids, enabled));
                }
                _ => log::warn!("ignoring invalid event link in state file: {entry}"),
            }
        }
        for entry in entries("alarms") {
            match (
                entry.get("alid").and_then(id_from_json),
                entry.get("enabled").and_then(Json::as_bool),
            ) {
                (Some(alid), Some(enabled)) => state.alarms.push((alid, enabled)),
                _ => log::warn!("ignoring invalid alarm in state file: {entry}"),
            }
        }
        for entry in entries("equipment_constants") {
            match (
                entry.get("ecid").and_then(id_from_json),
                entry.get("value").and_then(value_from_json),
            ) {
                (Some(ecid), Some(value)) => state.equipment_constants.push((ecid, value)),
                _ => log::warn!("ignoring invalid equipment constant in state file: {entry}"),
            }
        }
        Ok(state)
    }

    /// Read a state file, `None` if it doesn't exist.
    pub(crate) fn load(path: &Path) -> crate::Result<Option<Self>> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => {
                return Err(crate::Error::value(format!(
                    "failed to read {}: {err}",
                    path.display()
                )))
            }
        };
        let json: Json = serde_json::from_str(&text).map_err(|err| {
            crate::Error::value(format!("failed to parse {}: {err}", path.display()))
        })?;
        Self::from_json(&json).map(Some)
    }

    /// Write the state file (atomically, via a temporary file).
    pub(crate) fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(&self.to_json())?;
        let mut temp_name = path.as_os_str().to_owned();
        temp_name.push(".tmp");
        let temp_path = std::path::PathBuf::from(temp_name);
        {
            let mut file = fs::File::create(&temp_path)?;
            file.write_all(text.as_bytes())?;
            file.write_all(b"\n")?;
            file.sync_all()?;
        }
        fs::rename(&temp_path, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_roundtrip() {
        let state = PersistentState {
            reports: vec![
                (Id::from(1000), vec![Id::from(1001), Id::from("SV2")]),
                (Id::from("RPT"), vec![]),
            ],
            links: vec![(Id::from(50), vec![Id::from(1000)], true)],
            alarms: vec![(Id::from(25), true), (Id::from("AL"), false)],
            equipment_constants: vec![
                (Id::from(20), Value::Int(42)),
                (Id::from("EC2"), Value::from("text")),
                (Id::from(21), Value::Float(1.5)),
                (Id::from(22), Value::Bytes(vec![1, 2])),
                (Id::from(23), Value::Int(i128::from(u64::MAX))),
                (Id::from(24), Value::Int(-i128::from(u64::MAX))),
            ],
        };
        let json = state.to_json();
        assert_eq!(PersistentState::from_json(&json).unwrap(), state);

        // textual and numeric ids stay different
        let text = serde_json::to_string(&json).unwrap();
        let parsed: Json = serde_json::from_str(&text).unwrap();
        let restored = PersistentState::from_json(&parsed).unwrap();
        assert_eq!(restored.reports[1].0, Id::from("RPT"));
        assert_eq!(restored.reports[0].1[0], Id::from(1001));
    }

    #[test]
    fn wrong_version_rejected() {
        assert!(PersistentState::from_json(&json!({"version": 99})).is_err());
    }
}
