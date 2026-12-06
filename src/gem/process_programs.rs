//! Process program (recipe) storage for stream 7.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::secs::data_items::{ACKC7, PPGNT};
use crate::secs::Value;

/// Value for a `PPBODY` item: binary data is sent as `B`, not as text.
pub(crate) fn ppbody_value(body: Value) -> Value {
    match body {
        Value::Bytes(bytes) => match crate::secs::VarType::Binary.with(Value::Bytes(bytes.clone()))
        {
            Ok(var) => Value::Var(Box::new(var)),
            Err(_) => Value::Bytes(bytes),
        },
        other => other,
    }
}

/// Storage of the equipment's process programs (recipes), used to answer the host's stream 7
/// requests.
///
/// | Request | Method |
/// |---|---|
/// | S7F19 current process program list | [`list`](Self::list) |
/// | S7F5 process program request | [`get`](Self::get) |
/// | S7F1 process program load inquire | [`grant`](Self::grant) |
/// | S7F3 process program send | [`store`](Self::store) |
/// | S7F17 delete process program | [`delete`](Self::delete) |
///
/// Only `list` and `get` are required, the other methods deny by default (read-only storage).
/// The methods are called on the message handler thread.
pub trait ProcessProgramStore: Send + Sync {
    /// Names (PPIDs) of the available process programs.
    fn list(&self) -> Vec<String>;

    /// Get the body of a process program: `Value::Str` for text, `Value::Bytes` for binary
    /// programs. `None` if the program doesn't exist.
    fn get(&self, ppid: &str) -> Option<Value>;

    /// Check if a program of the given length (bytes) would be accepted, returns a `PPGNT`
    /// code.
    fn grant(&self, ppid: &str, length: u64) -> i64 {
        let _ = (ppid, length);
        PPGNT::WILL_NOT_ACCEPT
    }

    /// Store a process program sent by the host, returns an `ACKC7` code.
    fn store(&self, ppid: &str, body: &Value) -> i64 {
        let _ = (ppid, body);
        ACKC7::NO_PERMISSION
    }

    /// Delete process programs, all programs if `ppids` is empty. Returns an `ACKC7` code.
    fn delete(&self, ppids: &[String]) -> i64 {
        let _ = ppids;
        ACKC7::NO_PERMISSION
    }
}

/// Process programs stored as files in a directory, one file per program named like the PPID.
///
/// Text files are sent as ASCII (`A`), others as binary (`B`). PPIDs that are not usable as file
/// names (empty, containing path separators, starting with a dot) are rejected.
///
/// ```no_run
/// use std::sync::Arc;
/// use secsgem::gem::DirectoryProcessPrograms;
///
/// let programs = DirectoryProcessPrograms::new("/opt/oven/recipes").writable(true);
/// # let equipment: Arc<secsgem::gem::GemEquipmentHandler> = unimplemented!();
/// equipment.set_process_program_store(Arc::new(programs));
/// ```
#[derive(Debug, Clone)]
pub struct DirectoryProcessPrograms {
    directory: PathBuf,
    writable: bool,
    max_length: u64,
}

impl DirectoryProcessPrograms {
    /// Use the files in a directory, read-only.
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
            writable: false,
            max_length: 16 * 1024 * 1024,
        }
    }

    /// Allow the host to store and delete programs.
    pub fn writable(mut self, writable: bool) -> Self {
        self.writable = writable;
        self
    }

    /// Maximum program size accepted from the host (default 16 MiB).
    pub fn with_max_length(mut self, max_length: u64) -> Self {
        self.max_length = max_length;
        self
    }

    /// Directory containing the programs.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    fn path(&self, ppid: &str) -> Option<PathBuf> {
        let valid = !ppid.is_empty()
            && !ppid.starts_with('.')
            && !ppid
                .chars()
                .any(|c| matches!(c, '/' | '\\' | ':' | '\0') || c.is_control());
        valid.then(|| self.directory.join(ppid))
    }

    fn body_bytes(body: &Value) -> Option<Vec<u8>> {
        match body {
            Value::Str(text) => Some(text.as_bytes().to_vec()),
            Value::Bytes(bytes) => Some(bytes.clone()),
            Value::Var(var) => Self::body_bytes(&var.get()),
            Value::List(items) => items
                .iter()
                .map(|item| item.as_int().and_then(|i| u8::try_from(i).ok()))
                .collect(),
            Value::Int(i) => u8::try_from(*i).ok().map(|b| vec![b]),
            _ => None,
        }
    }

    fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
        let mut temp_name = path.as_os_str().to_owned();
        temp_name.push(".tmp");
        let temp_path = PathBuf::from(temp_name);
        {
            let mut file = fs::File::create(&temp_path)?;
            file.write_all(data)?;
            file.sync_all()?;
        }
        fs::rename(&temp_path, path)
    }
}

impl ProcessProgramStore for DirectoryProcessPrograms {
    fn list(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(&self.directory) else {
            log::warn!(
                "process program directory {} not readable",
                self.directory.display()
            );
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| !name.starts_with('.') && !name.ends_with(".tmp"))
            .collect();
        names.sort();
        names
    }

    fn get(&self, ppid: &str) -> Option<Value> {
        let data = fs::read(self.path(ppid)?).ok()?;
        Some(match String::from_utf8(data) {
            Ok(text) if text.is_ascii() => Value::Str(text),
            Ok(text) => Value::Bytes(text.into_bytes()),
            Err(err) => Value::Bytes(err.into_bytes()),
        })
    }

    fn grant(&self, ppid: &str, length: u64) -> i64 {
        if !self.writable {
            return PPGNT::WILL_NOT_ACCEPT;
        }
        if self.path(ppid).is_none() {
            return PPGNT::INVALID_PPID;
        }
        if length > self.max_length {
            return PPGNT::NO_SPACE;
        }
        PPGNT::OK
    }

    fn store(&self, ppid: &str, body: &Value) -> i64 {
        if !self.writable {
            return ACKC7::NO_PERMISSION;
        }
        let Some(path) = self.path(ppid) else {
            return ACKC7::PPID_NOT_FOUND;
        };
        let Some(data) = Self::body_bytes(body) else {
            return ACKC7::MODE_UNSUPPORTED;
        };
        if data.len() as u64 > self.max_length {
            return ACKC7::LENGTH_ERROR;
        }
        match Self::write_atomic(&path, &data) {
            Ok(()) => ACKC7::ACCEPTED,
            Err(err) => {
                log::error!("failed to store process program {ppid}: {err}");
                ACKC7::NO_PERMISSION
            }
        }
    }

    fn delete(&self, ppids: &[String]) -> i64 {
        if !self.writable {
            return ACKC7::NO_PERMISSION;
        }
        let ppids = if ppids.is_empty() {
            self.list()
        } else {
            ppids.to_vec()
        };
        // check all first, so nothing is deleted if one is missing
        let mut paths = Vec::new();
        for ppid in &ppids {
            match self.path(ppid) {
                Some(path) if path.is_file() => paths.push(path),
                _ => return ACKC7::PPID_NOT_FOUND,
            }
        }
        for path in paths {
            if let Err(err) = fs::remove_file(&path) {
                log::error!("failed to delete {}: {err}", path.display());
                return ACKC7::NO_PERMISSION;
            }
        }
        ACKC7::ACCEPTED
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("secsgem-pp-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn directory_store() {
        let dir = temp_dir("store");
        let store = DirectoryProcessPrograms::new(&dir);
        assert_eq!(store.store("A", &Value::from("x")), ACKC7::NO_PERMISSION);

        let store = store.writable(true).with_max_length(10);
        assert_eq!(store.grant("RECIPE1", 5), PPGNT::OK);
        assert_eq!(store.grant("RECIPE1", 11), PPGNT::NO_SPACE);
        assert_eq!(store.grant("../etc", 5), PPGNT::INVALID_PPID);
        assert_eq!(
            store.store("RECIPE1", &Value::from("T=180")),
            ACKC7::ACCEPTED
        );
        assert_eq!(
            store.store("RECIPE2", &Value::Bytes(vec![0, 255])),
            ACKC7::ACCEPTED
        );
        assert_eq!(
            store.store("../x", &Value::from("x")),
            ACKC7::PPID_NOT_FOUND
        );
        assert_eq!(
            store.store("BIG", &Value::from("01234567890")),
            ACKC7::LENGTH_ERROR
        );

        assert_eq!(store.list(), vec!["RECIPE1", "RECIPE2"]);
        assert_eq!(store.get("RECIPE1"), Some(Value::from("T=180")));
        assert_eq!(store.get("RECIPE2"), Some(Value::Bytes(vec![0, 255])));
        assert_eq!(store.get("MISSING"), None);

        assert_eq!(
            store.delete(&["RECIPE1".to_string(), "MISSING".to_string()]),
            ACKC7::PPID_NOT_FOUND
        );
        assert_eq!(store.list().len(), 2);
        assert_eq!(store.delete(&["RECIPE1".to_string()]), ACKC7::ACCEPTED);
        assert_eq!(store.list(), vec!["RECIPE2"]);
        assert_eq!(store.delete(&[]), ACKC7::ACCEPTED);
        assert!(store.list().is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }
}
