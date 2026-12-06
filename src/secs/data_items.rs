//! SECS data items.
//!
//! Each data item is a module with its definition (`DEF`), constants for its documented values and
//! constructors:
//!
//! ```
//! use secsgem::secs::data_items::{ACKC5, MDLN};
//!
//! let mdln = MDLN::with("secsgem").unwrap();
//! assert_eq!(mdln.to_string(), "<A \"secsgem\">");
//! assert_eq!(ACKC5::ACCEPTED, 0);
//! ```

use std::sync::LazyLock;

use crate::secs::variables::{ItemSpec, VarType, Variable};
use crate::secs::Value;
use crate::Result;

/// Documented value (range) of a data item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DataItemValue {
    /// first value of the range
    pub start: i64,
    /// last value of the range, if it is a range
    pub end: Option<i64>,
    /// description of the value
    pub description: &'static str,
    /// name of the constant for the value
    pub constant: Option<&'static str>,
}

/// Static definition of a data item.
#[derive(Debug)]
pub struct DataItemDef {
    /// name of the data item
    pub name: &'static str,
    /// description
    pub description: &'static str,
    /// allowed types
    pub types: &'static [VarType],
    /// item has an interchangeable type
    pub dynamic: bool,
    /// maximum length (-1 = unlimited)
    pub count: i64,
    /// documented values
    pub values: &'static [DataItemValue],
}

impl DataItemDef {
    /// Get the item specification.
    pub fn spec(&self) -> ItemSpec {
        ItemSpec {
            name: self.name.to_string(),
            types: self.types.to_vec(),
            dynamic: self.dynamic,
            count: self.count,
        }
    }

    /// Create an empty variable for the data item.
    pub fn create(&self) -> Variable {
        self.spec().create()
    }

    /// Create a variable for the data item with a value.
    pub fn create_with(&self, value: impl Into<Value>) -> Result<Variable> {
        let mut var = self.create();
        var.set(value)?;
        Ok(var)
    }

    /// Get the value of a named constant.
    pub fn constant(&self, name: &str) -> Option<i64> {
        self.values
            .iter()
            .find(|v| v.constant == Some(name))
            .map(|v| v.start)
    }

    /// Get the description of a value.
    pub fn value_description(&self, value: i64) -> Option<&'static str> {
        self.values
            .iter()
            .find(|v| match v.end {
                Some(end) => (v.start..=end).contains(&value),
                None => v.start == value,
            })
            .map(|v| v.description)
    }

    /// Format string of the data item.
    pub fn get_format(&self, showname: bool) -> String {
        self.spec().get_format(showname)
    }
}

mod generated {
    #![allow(missing_docs, unused_imports, clippy::all)]
    use super::DataItemDef;
    include!(concat!(env!("OUT_DIR"), "/data_items_gen.rs"));
}

pub use generated::*;

/// Container for data items, used for looking up data items by name.
#[derive(Debug, Clone)]
pub struct DataItems {
    items: Vec<ItemSpec>,
    defs: Vec<&'static DataItemDef>,
}

impl Default for DataItems {
    fn default() -> Self {
        Self::new()
    }
}

impl DataItems {
    /// Create a container with all predefined data items.
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            defs: ALL.to_vec(),
        }
    }

    /// Get the shared default container with the predefined data items.
    pub fn predefined() -> &'static DataItems {
        static PREDEFINED: LazyLock<DataItems> = LazyLock::new(DataItems::new);
        &PREDEFINED
    }

    /// Get the specification of a data item by name.
    pub fn item(&self, name: &str) -> Option<ItemSpec> {
        self.items
            .iter()
            .find(|i| i.name == name)
            .cloned()
            .or_else(|| self.defs.iter().find(|d| d.name == name).map(|d| d.spec()))
    }

    /// Get the static definition of a predefined data item.
    pub fn def(&self, name: &str) -> Option<&'static DataItemDef> {
        self.defs.iter().find(|d| d.name == name).copied()
    }

    /// Add or replace a custom data item.
    pub fn update(&mut self, spec: ItemSpec) {
        self.items.retain(|i| i.name != spec.name);
        self.items.push(spec);
    }

    /// Names of all data items.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.defs.iter().map(|d| d.name.to_string()).collect();
        for item in &self.items {
            if !names.contains(&item.name) {
                names.push(item.name.clone());
            }
        }
        names
    }
}
