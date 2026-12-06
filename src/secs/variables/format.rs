//! Data format descriptions used to generate variables for stream/function structures.

use std::fmt;

use super::{Array, Dynamic, List, VarType, Variable, ANY_VALUE_TYPES};
use crate::common::helpers::indent_block;

/// Specification of a single item (usually a data item) inside a data format.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemSpec {
    /// Name of the item.
    pub name: String,
    /// Allowed types; for non-dynamic items exactly one type.
    pub types: Vec<VarType>,
    /// Item has an interchangeable type.
    pub dynamic: bool,
    /// Maximum item count (-1 = unlimited).
    pub count: i64,
}

impl ItemSpec {
    /// Create a spec for a fixed typed item.
    pub fn fixed(name: impl Into<String>, typ: VarType, count: i64) -> Self {
        Self {
            name: name.into(),
            types: vec![typ],
            dynamic: false,
            count,
        }
    }

    /// Create a spec for an item with interchangeable types (empty = all types).
    pub fn dynamic(name: impl Into<String>, types: Vec<VarType>, count: i64) -> Self {
        Self {
            name: name.into(),
            types,
            dynamic: true,
            count,
        }
    }

    /// Spec for the `ANYVALUE` item accepting any type.
    pub fn any_value() -> Self {
        Self::dynamic("ANYVALUE", ANY_VALUE_TYPES.to_vec(), -1)
    }

    /// Create a variable for this spec.
    pub fn create(&self) -> Variable {
        if self.dynamic {
            Variable::Dynamic(Dynamic::new(self.types.clone(), self.count))
        } else {
            self.types[0].create(self.count)
        }
    }

    /// Format string of the item, see the Python `get_format` implementation.
    pub fn get_format(&self, showname: bool) -> String {
        let name = if showname { self.name.as_str() } else { "DATA" };
        let types = self
            .types
            .iter()
            .map(|t| t.text_code())
            .collect::<Vec<_>>()
            .join("/");

        if self.count > 0 {
            format!("{name}: {types}[{}]", self.count)
        } else {
            format!("{name}: {types}")
        }
    }
}

/// Description of the structure of a variable.
#[derive(Clone, Debug, PartialEq)]
pub enum DataFormat {
    /// Single item.
    Item(ItemSpec),
    /// List with named fields of different formats.
    List {
        /// Optional name of the list.
        name: Option<String>,
        /// Formats of the fields.
        items: Vec<DataFormat>,
    },
    /// List of items with the same format.
    Array(Box<DataFormat>),
}

impl DataFormat {
    /// Create an item format.
    pub fn item(spec: ItemSpec) -> Self {
        DataFormat::Item(spec)
    }

    /// Create an array format.
    pub fn array(item: DataFormat) -> Self {
        DataFormat::Array(Box::new(item))
    }

    /// Create a list format.
    pub fn list(name: Option<&str>, items: Vec<DataFormat>) -> Self {
        DataFormat::List {
            name: name.map(ToString::to_string),
            items,
        }
    }

    /// Format of `ANYVALUE` items.
    pub fn any_value() -> Self {
        DataFormat::Item(ItemSpec::any_value())
    }

    /// Name used when this format is a member of a list.
    pub fn name(&self) -> String {
        match self {
            DataFormat::Item(spec) => spec.name.clone(),
            DataFormat::List { name, .. } => name.clone().unwrap_or_else(|| "DATA".to_string()),
            DataFormat::Array(item) => item.list_name(),
        }
    }

    /// Name of a list format (the list name or "DATA").
    fn list_name(&self) -> String {
        match self {
            DataFormat::List {
                name: Some(name), ..
            } => name.clone(),
            DataFormat::Item(spec) => spec.name.clone(),
            _ => "DATA".to_string(),
        }
    }

    /// Generate an empty variable for this format.
    pub fn generate(&self) -> Variable {
        match self {
            DataFormat::Item(spec) => spec.create(),
            DataFormat::List { name, items } => Variable::List(List::new(name.as_deref(), items)),
            DataFormat::Array(item) => Variable::Array(Array::new((**item).clone(), -1)),
        }
    }

    /// Get a textual representation of the format.
    pub fn get_format(&self) -> String {
        match self {
            DataFormat::Array(item) => array_format(item, false),
            DataFormat::List { .. } => list_format(self, false),
            DataFormat::Item(spec) => spec.get_format(true),
        }
    }
}

fn array_format(item: &DataFormat, showname: bool) -> String {
    let array_name = if showname {
        format!("{}: ", item.list_name())
    } else {
        String::new()
    };

    let body = match item {
        DataFormat::List { .. } => list_format(item, false),
        DataFormat::Array(inner) => {
            list_format(&DataFormat::list(None, vec![(**inner).clone()]), false)
        }
        DataFormat::Item(spec) => spec.get_format(!showname),
    };

    format!("{array_name}[\n{}\n    ...\n]", indent_block(&body, 4))
}

fn list_format(format: &DataFormat, showname: bool) -> String {
    let (name, items) = match format {
        DataFormat::List { name, items } => (name, items),
        _ => return String::new(),
    };

    let array_name = if showname {
        format!("{}: ", name.clone().unwrap_or_else(|| "DATA".to_string()))
    } else {
        String::new()
    };

    let formatted = items
        .iter()
        .map(|item| match item {
            DataFormat::Array(inner) => indent_block(&array_format(inner, true), 4),
            DataFormat::List { .. } => indent_block(&list_format(item, true), 4),
            DataFormat::Item(spec) => indent_block(&spec.get_format(true), 4),
        })
        .collect::<Vec<_>>();

    format!("{array_name}{{\n{}\n}}", formatted.join("\n"))
}

impl fmt::Display for DataFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.get_format())
    }
}
