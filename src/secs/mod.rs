//! SECS-II message layer.

pub mod data_items;
pub mod functions;
pub mod handler;
pub mod sfdl;
mod value;
pub mod variables;

use std::fmt;

pub use functions::{FunctionDef, StreamFunction, StreamsFunctions};
pub use handler::{SecsHandler, StreamFunctionCallback};
pub use value::Value;
pub use variables::{DataFormat, ItemSpec, VarType, Variable};

#[doc(inline)]
pub use crate::{vdict, vlist};

/// Identifier for GEM objects (status variables, collection events, reports, ...).
///
/// SECS identifiers can be numeric or textual.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Id {
    /// numeric id
    Int(i128),
    /// textual id
    Str(String),
}

impl Id {
    /// Create an id from a value (integers and strings are supported).
    pub fn from_value(value: &Value) -> Option<Id> {
        match value {
            Value::Int(i) => Some(Id::Int(*i)),
            Value::Bool(b) => Some(Id::Int(i128::from(*b))),
            Value::Str(s) => Some(Id::Str(s.clone())),
            Value::Bytes(b) if b.len() == 1 => Some(Id::Int(i128::from(b[0]))),
            Value::List(items) if items.len() == 1 => Id::from_value(&items[0]),
            Value::Var(var) => Id::from_value(&var.get()),
            _ => None,
        }
    }

    /// Create an id from a variable.
    pub fn from_variable(var: &Variable) -> Option<Id> {
        Id::from_value(&var.get())
    }

    /// Check if this is a numeric id.
    pub fn is_int(&self) -> bool {
        matches!(self, Id::Int(_))
    }

    /// Default SECS type for this id (U4 for numeric ids, A for textual ids).
    pub fn default_type(&self) -> VarType {
        match self {
            Id::Int(_) => VarType::U4,
            Id::Str(_) => VarType::String,
        }
    }

    /// Get the id as SECS variable with its default type.
    pub fn to_variable(&self) -> Variable {
        let mut var = self.default_type().create(-1);
        var.set(Value::from(self)).unwrap_or_default();
        var
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Id::Int(i) => write!(f, "{i}"),
            Id::Str(s) => write!(f, "{s}"),
        }
    }
}

macro_rules! impl_id_from_int {
    ($($t:ty),*) => {
        $(impl From<$t> for Id {
            fn from(v: $t) -> Self {
                Id::Int(v as i128)
            }
        })*
    };
}

impl_id_from_int!(i8, i16, i32, i64, i128, u8, u16, u32, u64, usize);

impl From<&str> for Id {
    fn from(v: &str) -> Self {
        Id::Str(v.to_string())
    }
}

impl From<String> for Id {
    fn from(v: String) -> Self {
        Id::Str(v)
    }
}

impl From<&Id> for Id {
    fn from(v: &Id) -> Self {
        v.clone()
    }
}
