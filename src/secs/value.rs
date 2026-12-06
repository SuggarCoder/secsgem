//! Dynamically typed value used to set and get SECS variable contents.
//!
//! SECS variables are strongly typed on the wire, but the values used to fill them can come in many
//! shapes (a number, a string, a list of values, a dictionary of named fields, ...). [`Value`] models
//! these shapes, similar to the native types accepted by the original Python implementation.

use std::fmt;

use crate::secs::variables::Variable;

/// Dynamically typed value.
#[derive(Clone, Debug, Default)]
pub enum Value {
    /// No value.
    #[default]
    None,
    /// Boolean value.
    Bool(bool),
    /// Integer value (large enough for all signed and unsigned SECS integers).
    Int(i128),
    /// Floating point value.
    Float(f64),
    /// Text value.
    Str(String),
    /// Raw bytes.
    Bytes(Vec<u8>),
    /// List of values.
    List(Vec<Value>),
    /// Ordered dictionary of named values.
    Dict(Vec<(String, Value)>),
    /// Already typed SECS variable.
    Var(Box<Variable>),
}

impl Value {
    /// Create a bytes value.
    pub fn bytes(data: impl Into<Vec<u8>>) -> Self {
        Value::Bytes(data.into())
    }

    /// Check if the value is [`Value::None`].
    pub fn is_none(&self) -> bool {
        matches!(self, Value::None)
    }

    /// Get the value as integer, if it is a boolean or integer (or a variable holding one).
    pub fn as_int(&self) -> Option<i128> {
        match self {
            Value::Bool(b) => Some(i128::from(*b)),
            Value::Int(i) => Some(*i),
            Value::Var(var) => var.get().as_int(),
            _ => None,
        }
    }

    /// Get the value as float, if it is numeric.
    pub fn as_float(&self) -> Option<f64> {
        match self {
            Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            #[allow(clippy::cast_precision_loss)]
            Value::Int(i) => Some(*i as f64),
            Value::Float(f) => Some(*f),
            Value::Var(var) => var.get().as_float(),
            _ => None,
        }
    }

    /// Get the value as boolean, if it is a boolean.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            Value::Var(var) => var.get().as_bool(),
            _ => None,
        }
    }

    /// Get the value as string slice, if it is a string.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    /// Get the value as bytes, if it is a byte array.
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Value::Bytes(b) => Some(b),
            _ => None,
        }
    }

    /// Get the value as list, if it is a list.
    pub fn as_list(&self) -> Option<&[Value]> {
        match self {
            Value::List(l) => Some(l),
            _ => None,
        }
    }

    /// Get a field of a dictionary value.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Dict(items) => items.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// Get an item of a list value.
    pub fn at(&self, index: usize) -> Option<&Value> {
        match self {
            Value::List(items) => items.get(index),
            _ => None,
        }
    }

    /// Number of items for lists, dictionaries, strings and bytes.
    pub fn len(&self) -> usize {
        match self {
            Value::List(l) => l.len(),
            Value::Dict(d) => d.len(),
            Value::Str(s) => s.chars().count(),
            Value::Bytes(b) => b.len(),
            Value::Var(v) => v.len(),
            _ => 0,
        }
    }

    /// Check if the value has no items.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Resolve variable values to their plain value.
    pub fn plain(&self) -> Value {
        match self {
            Value::Var(var) => var.get(),
            other => other.clone(),
        }
    }

    pub(crate) fn type_name(&self) -> &'static str {
        match self {
            Value::None => "NoneType",
            Value::Bool(_) => "bool",
            Value::Int(_) => "int",
            Value::Float(_) => "float",
            Value::Str(_) => "str",
            Value::Bytes(_) => "bytes",
            Value::List(_) => "list",
            Value::Dict(_) => "dict",
            Value::Var(_) => "Variable",
        }
    }
}

/// Format a float the way Python's `str(float)` does.
pub(crate) fn format_float(value: f64) -> String {
    if value.is_nan() {
        return "nan".into();
    }
    if value.is_infinite() {
        return if value > 0.0 {
            "inf".into()
        } else {
            "-inf".into()
        };
    }

    let abs = value.abs();
    if abs != 0.0 && !(1e-4..1e16).contains(&abs) {
        let formatted = format!("{value:e}");
        let (mantissa, exponent) = formatted.split_once('e').unwrap_or((&formatted, "0"));
        let exponent: i32 = exponent.parse().unwrap_or(0);
        let sign = if exponent < 0 { '-' } else { '+' };
        return format!("{mantissa}e{sign}{:02}", exponent.abs());
    }

    let formatted = format!("{value}");
    if formatted.contains('.') {
        formatted
    } else {
        format!("{formatted}.0")
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::None => write!(f, "None"),
            Value::Bool(b) => write!(f, "{}", if *b { "True" } else { "False" }),
            Value::Int(i) => write!(f, "{i}"),
            Value::Float(v) => write!(f, "{}", format_float(*v)),
            Value::Str(s) => write!(f, "{s:?}"),
            Value::Bytes(b) => {
                write!(f, "b\"")?;
                for byte in b {
                    if byte.is_ascii_graphic() || *byte == b' ' {
                        write!(f, "{}", *byte as char)?;
                    } else {
                        write!(f, "\\x{byte:02x}")?;
                    }
                }
                write!(f, "\"")
            }
            Value::List(items) => {
                write!(f, "[")?;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{item}")?;
                }
                write!(f, "]")
            }
            Value::Dict(items) => {
                write!(f, "{{")?;
                for (i, (key, item)) in items.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{key:?}: {item}")?;
                }
                write!(f, "}}")
            }
            Value::Var(var) => write!(f, "{var}"),
        }
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Value::None, Value::None) => true,
            (Value::Var(a), Value::Var(b)) => a.get() == b.get(),
            (Value::Var(a), b) => &a.get() == b,
            (a, Value::Var(b)) => a == &b.get(),
            (Value::Str(a), Value::Str(b)) => a == b,
            (Value::Bytes(a), Value::Bytes(b)) => a == b,
            (Value::List(a), Value::List(b)) => a == b,
            (Value::Dict(a), Value::Dict(b)) => a == b,
            (Value::Float(_), _) | (_, Value::Float(_)) => {
                match (self.as_float(), other.as_float()) {
                    (Some(a), Some(b)) => a == b,
                    _ => false,
                }
            }
            _ => match (self.as_int(), other.as_int()) {
                (Some(a), Some(b)) => a == b,
                _ => false,
            },
        }
    }
}

macro_rules! impl_from_int {
    ($($t:ty),*) => {
        $(impl From<$t> for Value {
            fn from(v: $t) -> Self {
                Value::Int(i128::from(v))
            }
        })*
    };
}

impl_from_int!(i8, i16, i32, i64, i128, u8, u16, u32, u64);

impl From<usize> for Value {
    fn from(v: usize) -> Self {
        Value::Int(v as i128)
    }
}

impl From<isize> for Value {
    fn from(v: isize) -> Self {
        Value::Int(v as i128)
    }
}

impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}

impl From<f32> for Value {
    fn from(v: f32) -> Self {
        Value::Float(f64::from(v))
    }
}

impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::Float(v)
    }
}

impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::Str(v.to_string())
    }
}

impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::Str(v)
    }
}

impl From<&String> for Value {
    fn from(v: &String) -> Self {
        Value::Str(v.clone())
    }
}

impl From<&[u8]> for Value {
    fn from(v: &[u8]) -> Self {
        Value::Bytes(v.to_vec())
    }
}

impl<const N: usize> From<&[u8; N]> for Value {
    fn from(v: &[u8; N]) -> Self {
        Value::Bytes(v.to_vec())
    }
}

impl<T: Into<Value>> From<Vec<T>> for Value {
    fn from(v: Vec<T>) -> Self {
        Value::List(v.into_iter().map(Into::into).collect())
    }
}

impl<T: Into<Value>, const N: usize> From<[T; N]> for Value {
    fn from(v: [T; N]) -> Self {
        Value::List(v.into_iter().map(Into::into).collect())
    }
}

impl From<Variable> for Value {
    fn from(v: Variable) -> Self {
        Value::Var(Box::new(v))
    }
}

impl From<&Variable> for Value {
    fn from(v: &Variable) -> Self {
        Value::Var(Box::new(v.clone()))
    }
}

impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(v: Option<T>) -> Self {
        v.map_or(Value::None, Into::into)
    }
}

impl From<&Value> for Value {
    fn from(v: &Value) -> Self {
        v.clone()
    }
}

impl From<crate::secs::Id> for Value {
    fn from(v: crate::secs::Id) -> Self {
        match v {
            crate::secs::Id::Int(i) => Value::Int(i),
            crate::secs::Id::Str(s) => Value::Str(s),
        }
    }
}

impl From<&crate::secs::Id> for Value {
    fn from(v: &crate::secs::Id) -> Self {
        v.clone().into()
    }
}

macro_rules! impl_eq_prim {
    ($($t:ty),*) => {
        $(impl PartialEq<$t> for Value {
            #[allow(clippy::cmp_owned)]
            fn eq(&self, other: &$t) -> bool {
                *self == Value::from(*other)
            }
        })*
    };
}

impl_eq_prim!(i8, i16, i32, i64, i128, u8, u16, u32, u64, usize, bool, f32, f64);

impl PartialEq<&str> for Value {
    fn eq(&self, other: &&str) -> bool {
        matches!(self, Value::Str(s) if s == other)
    }
}

impl PartialEq<str> for Value {
    fn eq(&self, other: &str) -> bool {
        matches!(self, Value::Str(s) if s == other)
    }
}

/// Create a [`Value::List`] from a list of expressions convertible into [`Value`].
///
/// ```
/// use secsgem::secs::vlist;
/// let value = vlist![1, "text", 2.5];
/// assert_eq!(value.len(), 3);
/// ```
#[macro_export]
macro_rules! vlist {
    () => { $crate::secs::Value::List(::std::vec::Vec::new()) };
    ($($item:expr),+ $(,)?) => {
        $crate::secs::Value::List(::std::vec![$($crate::secs::Value::from($item)),+])
    };
}

/// Create a [`Value::Dict`] from `key => value` pairs.
///
/// ```
/// use secsgem::secs::vdict;
/// let value = vdict! { "DATAID" => 1, "CEID" => 1337 };
/// assert_eq!(value.get("CEID").and_then(|v| v.as_int()), Some(1337));
/// ```
#[macro_export]
macro_rules! vdict {
    () => { $crate::secs::Value::Dict(::std::vec::Vec::new()) };
    ($($key:expr => $item:expr),+ $(,)?) => {
        $crate::secs::Value::Dict(::std::vec![$((::std::string::String::from($key), $crate::secs::Value::from($item))),+])
    };
}
