//! SECS-II variable types.
//!
//! A [`Variable`] combines a SECS data type (and its constraints, like the maximum number of items)
//! with a value. Variables can be encoded to and decoded from the SECS-II wire format.

mod array;
mod binary;
mod boolean;
mod dynamic;
mod format;
mod list;
mod number;
mod text;

use std::fmt;

pub use array::Array;
pub use binary::Binary;
pub use boolean::Boolean;
pub use dynamic::Dynamic;
pub use format::{DataFormat, ItemSpec};
pub use list::List;
pub use number::{NumKind, Number};
pub use text::{Text, TextKind};

use crate::secs::Value;
use crate::{Error, Result};

/// SECS-II data type of a variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VarType {
    /// List of items with same type (L)
    Array,
    /// Binary (B)
    Binary,
    /// Boolean (BOOLEAN)
    Boolean,
    /// ASCII string (A)
    String,
    /// JIS-8 string (J)
    Jis8,
    /// 1 byte signed integer
    I1,
    /// 2 byte signed integer
    I2,
    /// 4 byte signed integer
    I4,
    /// 8 byte signed integer
    I8,
    /// 1 byte unsigned integer
    U1,
    /// 2 byte unsigned integer
    U2,
    /// 4 byte unsigned integer
    U4,
    /// 8 byte unsigned integer
    U8,
    /// 4 byte float
    F4,
    /// 8 byte float
    F8,
}

/// Default order of types used when matching a value without type restrictions.
pub(crate) const DEFAULT_MATCH_ORDER: [VarType; 13] = [
    VarType::Boolean,
    VarType::U1,
    VarType::U2,
    VarType::U4,
    VarType::U8,
    VarType::I1,
    VarType::I2,
    VarType::I4,
    VarType::I8,
    VarType::F4,
    VarType::F8,
    VarType::String,
    VarType::Binary,
];

/// All types accepted by the `ANYVALUE` dynamic type.
pub const ANY_VALUE_TYPES: [VarType; 14] = [
    VarType::Array,
    VarType::Boolean,
    VarType::U1,
    VarType::U2,
    VarType::U4,
    VarType::U8,
    VarType::I1,
    VarType::I2,
    VarType::I4,
    VarType::I8,
    VarType::F4,
    VarType::F8,
    VarType::String,
    VarType::Binary,
];

impl VarType {
    /// SECS-II format code of the type.
    pub fn format_code(self) -> u8 {
        match self {
            VarType::Array => 0o00,
            VarType::Binary => 0o10,
            VarType::Boolean => 0o11,
            VarType::String => 0o20,
            VarType::Jis8 => 0o21,
            VarType::I8 => 0o30,
            VarType::I1 => 0o31,
            VarType::I2 => 0o32,
            VarType::I4 => 0o34,
            VarType::F8 => 0o40,
            VarType::F4 => 0o44,
            VarType::U8 => 0o50,
            VarType::U1 => 0o51,
            VarType::U2 => 0o52,
            VarType::U4 => 0o54,
        }
    }

    /// Get the type for a format code.
    pub fn from_format_code(code: u8) -> Option<VarType> {
        Some(match code {
            0o00 => VarType::Array,
            0o10 => VarType::Binary,
            0o11 => VarType::Boolean,
            0o20 => VarType::String,
            0o21 => VarType::Jis8,
            0o30 => VarType::I8,
            0o31 => VarType::I1,
            0o32 => VarType::I2,
            0o34 => VarType::I4,
            0o40 => VarType::F8,
            0o44 => VarType::F4,
            0o50 => VarType::U8,
            0o51 => VarType::U1,
            0o52 => VarType::U2,
            0o54 => VarType::U4,
            _ => return None,
        })
    }

    /// SML text code of the type.
    pub fn text_code(self) -> &'static str {
        match self {
            VarType::Array => "L",
            VarType::Binary => "B",
            VarType::Boolean => "BOOLEAN",
            VarType::String => "A",
            VarType::Jis8 => "J",
            VarType::I1 => "I1",
            VarType::I2 => "I2",
            VarType::I4 => "I4",
            VarType::I8 => "I8",
            VarType::U1 => "U1",
            VarType::U2 => "U2",
            VarType::U4 => "U4",
            VarType::U8 => "U8",
            VarType::F4 => "F4",
            VarType::F8 => "F8",
        }
    }

    /// Class name of the type.
    pub fn name(self) -> &'static str {
        match self {
            VarType::Array => "Array",
            VarType::Binary => "Binary",
            VarType::Boolean => "Boolean",
            VarType::String => "String",
            VarType::Jis8 => "JIS8",
            other => other.text_code(),
        }
    }

    pub(crate) fn num_kind(self) -> Option<NumKind> {
        Some(match self {
            VarType::I1 => NumKind::I1,
            VarType::I2 => NumKind::I2,
            VarType::I4 => NumKind::I4,
            VarType::I8 => NumKind::I8,
            VarType::U1 => NumKind::U1,
            VarType::U2 => NumKind::U2,
            VarType::U4 => NumKind::U4,
            VarType::U8 => NumKind::U8,
            VarType::F4 => NumKind::F4,
            VarType::F8 => NumKind::F8,
            _ => return None,
        })
    }

    /// Check if a value is of one of the preferred native types for this variable type.
    pub(crate) fn is_preferred(self, value: &Value) -> bool {
        match self {
            VarType::Array => matches!(value, Value::List(_)),
            VarType::Binary => matches!(value, Value::Bytes(_)),
            VarType::Boolean => matches!(value, Value::Bool(_)),
            VarType::String | VarType::Jis8 => matches!(value, Value::Bytes(_) | Value::Str(_)),
            VarType::F4 | VarType::F8 => matches!(value, Value::Float(_)),
            _ => matches!(value, Value::Int(_) | Value::Bool(_)),
        }
    }

    /// Create a new empty variable of this type with a maximum item count (-1 = unlimited).
    pub fn create(self, count: i64) -> Variable {
        match self {
            VarType::Array => Variable::Array(Array::new(DataFormat::any_value(), count)),
            VarType::Binary => Variable::Binary(Binary::new(count)),
            VarType::Boolean => Variable::Boolean(Boolean::new(count)),
            VarType::String => Variable::Text(Text::new(TextKind::String, count)),
            VarType::Jis8 => Variable::Text(Text::new(TextKind::Jis8, count)),
            other => Variable::Number(Number::new(other.num_kind().expect("numeric type"), count)),
        }
    }

    /// Create a new variable of this type with a value.
    pub fn with(self, value: impl Into<Value>) -> Result<Variable> {
        let mut var = self.create(-1);
        let value = value.into();
        // like the Python constructors, a `None` value leaves the variable empty
        if !value.is_none() {
            var.set(value)?;
        }
        Ok(var)
    }
}

impl fmt::Display for VarType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name())
    }
}

/// A typed SECS-II variable.
#[derive(Clone, Debug)]
pub enum Variable {
    /// List with named fields of different types
    List(List),
    /// List with items of the same type
    Array(Array),
    /// Binary data
    Binary(Binary),
    /// Boolean values
    Boolean(Boolean),
    /// Text (ASCII or JIS-8)
    Text(Text),
    /// Numeric values
    Number(Number),
    /// Variable with interchangeable type
    Dynamic(Dynamic),
}

impl Variable {
    /// Create a binary variable from a value.
    pub fn binary(value: impl Into<Value>) -> Result<Variable> {
        VarType::Binary.with(value)
    }

    /// Create a boolean variable from a value.
    pub fn boolean(value: impl Into<Value>) -> Result<Variable> {
        VarType::Boolean.with(value)
    }

    /// Create a string (A) variable from a value.
    pub fn string(value: impl Into<Value>) -> Result<Variable> {
        VarType::String.with(value)
    }

    /// Create a JIS-8 (J) variable from a value.
    pub fn jis8(value: impl Into<Value>) -> Result<Variable> {
        VarType::Jis8.with(value)
    }

    /// Create a numeric variable of a type from a value.
    pub fn number(typ: VarType, value: impl Into<Value>) -> Result<Variable> {
        typ.with(value)
    }

    /// Create a U1 variable.
    pub fn u1(value: impl Into<Value>) -> Result<Variable> {
        VarType::U1.with(value)
    }

    /// Create a U2 variable.
    pub fn u2(value: impl Into<Value>) -> Result<Variable> {
        VarType::U2.with(value)
    }

    /// Create a U4 variable.
    pub fn u4(value: impl Into<Value>) -> Result<Variable> {
        VarType::U4.with(value)
    }

    /// Create a U8 variable.
    pub fn u8(value: impl Into<Value>) -> Result<Variable> {
        VarType::U8.with(value)
    }

    /// Create a I1 variable.
    pub fn i1(value: impl Into<Value>) -> Result<Variable> {
        VarType::I1.with(value)
    }

    /// Create a I2 variable.
    pub fn i2(value: impl Into<Value>) -> Result<Variable> {
        VarType::I2.with(value)
    }

    /// Create a I4 variable.
    pub fn i4(value: impl Into<Value>) -> Result<Variable> {
        VarType::I4.with(value)
    }

    /// Create a I8 variable.
    pub fn i8(value: impl Into<Value>) -> Result<Variable> {
        VarType::I8.with(value)
    }

    /// Create a F4 variable.
    pub fn f4(value: impl Into<Value>) -> Result<Variable> {
        VarType::F4.with(value)
    }

    /// Create a F8 variable.
    pub fn f8(value: impl Into<Value>) -> Result<Variable> {
        VarType::F8.with(value)
    }

    /// Create an array variable for an item format with a value.
    pub fn array(item_format: DataFormat, value: impl Into<Value>) -> Result<Variable> {
        let mut var = Variable::Array(Array::new(item_format, -1));
        var.set(value)?;
        Ok(var)
    }

    /// Create a variable with a value, choosing the type automatically.
    ///
    /// Lists become arrays of `ANYVALUE`, other values are matched in the default type order.
    pub fn auto(value: impl Into<Value>) -> Result<Variable> {
        let mut var = Variable::Dynamic(Dynamic::new(ANY_VALUE_TYPES.to_vec(), -1));
        var.set(value)?;
        Ok(match var {
            Variable::Dynamic(dynamic) => dynamic.into_inner().unwrap_or(var_placeholder()),
            other => other,
        })
    }

    /// Generate a variable from a data format.
    pub fn generate(format: &DataFormat) -> Variable {
        format.generate()
    }

    /// Get the SECS type of the variable (resolving dynamic variables to their current type).
    pub fn var_type(&self) -> Option<VarType> {
        match self {
            Variable::List(_) | Variable::Array(_) => Some(VarType::Array),
            Variable::Binary(_) => Some(VarType::Binary),
            Variable::Boolean(_) => Some(VarType::Boolean),
            Variable::Text(t) => Some(t.var_type()),
            Variable::Number(n) => Some(n.var_type()),
            Variable::Dynamic(d) => d.value().and_then(Variable::var_type),
        }
    }

    /// Get the format code of the variable.
    pub fn format_code(&self) -> Option<u8> {
        self.var_type().map(VarType::format_code)
    }

    /// Get the text code of the variable.
    pub fn text_code(&self) -> &'static str {
        self.var_type().map_or("", VarType::text_code)
    }

    /// Check if this is a dynamic variable.
    pub fn is_dynamic(&self) -> bool {
        matches!(self, Variable::Dynamic(_))
    }

    /// Resolve dynamic variables to the contained variable.
    pub fn resolved(&self) -> &Variable {
        match self {
            Variable::Dynamic(d) => d.value().map_or(self, Variable::resolved),
            other => other,
        }
    }

    fn resolved_mut(&mut self) -> &mut Variable {
        let filled_dynamic = matches!(self, Variable::Dynamic(d) if d.value().is_some());
        if filled_dynamic {
            if let Variable::Dynamic(d) = self {
                return d.value_mut().expect("checked").resolved_mut();
            }
        }
        self
    }

    /// Set the value of the variable.
    pub fn set(&mut self, value: impl Into<Value>) -> Result<()> {
        let value = value.into();

        if let Variable::Dynamic(d) = self {
            return d.set(value);
        }

        if let Value::Var(var) = value {
            return self.set_from_variable(*var);
        }

        match self {
            Variable::List(v) => v.set(value),
            Variable::Array(v) => v.set(value),
            Variable::Binary(v) => v.set(value),
            Variable::Boolean(v) => v.set(value),
            Variable::Text(v) => v.set(value),
            Variable::Number(v) => v.set(value),
            Variable::Dynamic(_) => unreachable!(),
        }
    }

    fn set_from_variable(&mut self, var: Variable) -> Result<()> {
        let var = match var {
            Variable::Dynamic(d) => match d.into_inner() {
                Some(inner) => inner,
                None => return Err(Error::value("Can't set value from empty dynamic variable")),
            },
            other => other,
        };

        match (&mut *self, var) {
            (Variable::List(target), Variable::List(source)) => {
                if target.len() != source.len() {
                    return Err(Error::typ("Wrong list structure"));
                }
                target.set(source.get())
            }
            (Variable::Array(target), Variable::Array(source)) => target.set(source.get()),
            (Variable::Binary(target), Variable::Binary(source)) => {
                target.set(source.get_bytes_value())
            }
            (Variable::Boolean(target), Variable::Boolean(source)) => {
                target.set(Value::from(source.values().to_vec()))
            }
            (Variable::Text(target), Variable::Text(source)) if target.kind() == source.kind() => {
                target.set(Value::Str(source.value().to_string()))
            }
            (Variable::Number(target), Variable::Number(source))
                if target.kind() == source.kind() =>
            {
                target.set(source.list_value())
            }
            (target, source) => Err(Error::typ(format!(
                "Wrong type {} when expecting {}",
                source.type_name(),
                target.type_name()
            ))),
        }
    }

    pub(crate) fn type_name(&self) -> &'static str {
        match self {
            Variable::List(_) => "List",
            Variable::Array(_) => "Array",
            Variable::Dynamic(_) => "Dynamic",
            other => other.var_type().map_or("Unknown", VarType::name),
        }
    }

    /// Get the value of the variable.
    pub fn get(&self) -> Value {
        match self {
            Variable::List(v) => v.get(),
            Variable::Array(v) => v.get(),
            Variable::Binary(v) => v.get(),
            Variable::Boolean(v) => v.get(),
            Variable::Text(v) => v.get(),
            Variable::Number(v) => v.get(),
            Variable::Dynamic(v) => v.get(),
        }
    }

    /// Check if the variable supports a value.
    pub fn supports_value(&self, value: &Value) -> bool {
        match self {
            Variable::Binary(v) => v.supports_value(value),
            Variable::Boolean(v) => v.supports_value(value),
            Variable::Text(v) => v.supports_value(value),
            Variable::Number(v) => v.supports_value(value),
            Variable::Array(v) => v.supports_value(value),
            Variable::List(v) => v.supports_value(value),
            Variable::Dynamic(v) => v.supports_value(value),
        }
    }

    /// Number of items in the variable.
    pub fn len(&self) -> usize {
        match self {
            Variable::List(v) => v.len(),
            Variable::Array(v) => v.len(),
            Variable::Binary(v) => v.len(),
            Variable::Boolean(v) => v.len(),
            Variable::Text(v) => v.len(),
            Variable::Number(v) => v.len(),
            Variable::Dynamic(v) => v.len(),
        }
    }

    /// Check if the variable has no items.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Encode the variable to SECS-II data.
    pub fn encode(&self) -> Result<Vec<u8>> {
        match self {
            Variable::List(v) => v.encode(),
            Variable::Array(v) => v.encode(),
            Variable::Binary(v) => v.encode(),
            Variable::Boolean(v) => v.encode(),
            Variable::Text(v) => v.encode(),
            Variable::Number(v) => v.encode(),
            Variable::Dynamic(v) => v.encode(),
        }
    }

    /// Decode SECS-II data into the variable, starting at a position.
    ///
    /// Returns the position after the decoded data.
    pub fn decode(&mut self, data: &[u8], start: usize) -> Result<usize> {
        match self {
            Variable::List(v) => v.decode(data, start),
            Variable::Array(v) => v.decode(data, start),
            Variable::Binary(v) => v.decode(data, start),
            Variable::Boolean(v) => v.decode(data, start),
            Variable::Text(v) => v.decode(data, start),
            Variable::Number(v) => v.decode(data, start),
            Variable::Dynamic(v) => v.decode(data, start),
        }
    }

    /// Get a named field of a list variable.
    pub fn field(&self, name: &str) -> Option<&Variable> {
        match self.resolved() {
            Variable::List(list) => list.field(name),
            _ => None,
        }
    }

    /// Get a mutable named field of a list variable.
    pub fn field_mut(&mut self, name: &str) -> Option<&mut Variable> {
        match self.resolved_mut() {
            Variable::List(list) => list.field_mut(name),
            _ => None,
        }
    }

    /// Set the value of a named field of a list variable.
    pub fn set_field(&mut self, name: &str, value: impl Into<Value>) -> Result<()> {
        self.field_mut(name)
            .ok_or_else(|| Error::key(name.to_string()))?
            .set(value)
    }

    /// Get a child variable by index (list fields or array items).
    pub fn at(&self, index: usize) -> Option<&Variable> {
        match self.resolved() {
            Variable::List(list) => list.at(index),
            Variable::Array(array) => array.at(index),
            _ => None,
        }
    }

    /// Get a mutable child variable by index (list fields or array items).
    pub fn at_mut(&mut self, index: usize) -> Option<&mut Variable> {
        match self.resolved_mut() {
            Variable::List(list) => list.at_mut(index),
            Variable::Array(array) => array.at_mut(index),
            _ => None,
        }
    }

    /// Get the value of a single item (for scalar types) by index.
    pub fn item(&self, index: usize) -> Option<Value> {
        match self.resolved() {
            Variable::List(list) => list.at(index).map(Variable::get),
            Variable::Array(array) => array.at(index).map(Variable::get),
            Variable::Binary(v) => v.item(index),
            Variable::Boolean(v) => v.values().get(index).map(|b| Value::Bool(*b)),
            Variable::Text(v) => v
                .value()
                .chars()
                .nth(index)
                .map(|c| Value::Str(c.to_string())),
            Variable::Number(v) => v.item(index),
            Variable::Dynamic(_) => None,
        }
    }

    /// Iterate over child variables (list fields or array items).
    pub fn children(&self) -> std::slice::Iter<'_, Variable> {
        match self.resolved() {
            Variable::Array(array) => array.items().iter(),
            Variable::List(list) => list.values().iter(),
            _ => [].iter(),
        }
    }

    /// Append an item to an array variable.
    pub fn append(&mut self, value: impl Into<Value>) -> Result<()> {
        match self.resolved_mut() {
            Variable::Array(array) => array.append(value),
            other => Err(Error::typ(format!(
                "{} has no attribute 'append'",
                other.type_name()
            ))),
        }
    }

    /// Get the variable name (data item name for data items).
    pub fn name(&self) -> Option<&str> {
        match self {
            Variable::List(list) => Some(list.name()),
            Variable::Array(array) => Some(array.name()),
            _ => None,
        }
    }
}

fn var_placeholder() -> Variable {
    Variable::Text(Text::new(TextKind::String, -1))
}

impl fmt::Display for Variable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Variable::List(v) => v.fmt(f),
            Variable::Array(v) => v.fmt(f),
            Variable::Binary(v) => v.fmt(f),
            Variable::Boolean(v) => v.fmt(f),
            Variable::Text(v) => v.fmt(f),
            Variable::Number(v) => v.fmt(f),
            Variable::Dynamic(v) => v.fmt(f),
        }
    }
}

impl PartialEq for Variable {
    fn eq(&self, other: &Self) -> bool {
        self.get() == other.get()
    }
}

impl PartialEq<Value> for Variable {
    fn eq(&self, other: &Value) -> bool {
        // Python compares against the raw internal value (bytearray for Binary, list for numbers/booleans)
        match (self.resolved(), other) {
            (Variable::Binary(b), Value::Bytes(bytes)) => return b.bytes() == bytes.as_slice(),
            (Variable::Number(n), Value::List(_)) => return &n.list_value() == other,
            (Variable::Boolean(b), Value::List(_)) => {
                return &Value::from(b.values().to_vec()) == other
            }
            _ => {}
        }

        let own = self.get();
        match (&own, other) {
            (Value::List(items), Value::List(_)) => &Value::List(items.clone()) == other,
            (Value::List(items), single) if items.len() == 1 => &items[0] == single,
            _ => &own == other,
        }
    }
}

macro_rules! impl_var_eq {
    ($($t:ty),*) => {
        $(impl PartialEq<$t> for Variable {
            #[allow(clippy::cmp_owned)]
            fn eq(&self, other: &$t) -> bool {
                *self == Value::from(other.clone())
            }
        })*
    };
}

impl_var_eq!(i8, i16, i32, i64, i128, u8, u16, u32, u64, usize, bool, f32, f64, &str, String);

/// Encode an item header for a format code and data length.
pub(crate) fn encode_item_header(
    format_code: u8,
    length: usize,
    type_name: &str,
) -> Result<Vec<u8>> {
    if length > 0xFF_FFFF {
        return Err(Error::value(format!(
            "Encoding {type_name} not possible, data length too big {length}"
        )));
    }

    let format = format_code << 2;
    #[allow(clippy::cast_possible_truncation)]
    Ok(if length > 0xFFFF {
        vec![
            format | 3,
            (length >> 16) as u8,
            (length >> 8) as u8,
            length as u8,
        ]
    } else if length > 0xFF {
        vec![format | 2, (length >> 8) as u8, length as u8]
    } else {
        vec![format | 1, length as u8]
    })
}

/// Decode an item header.
///
/// Returns the position after the header, the format code and the data length.
pub(crate) fn decode_item_header(
    data: &[u8],
    start: usize,
    expected_format: Option<u8>,
    type_name: &str,
) -> Result<(usize, u8, usize)> {
    if data.is_empty() {
        return Err(Error::value(format!(
            "Decoding for {type_name} without any text"
        )));
    }

    let mut pos = start;
    let format_byte = *data.get(pos).ok_or_else(|| {
        Error::index(format!(
            "Decoding position {pos} out of range for {type_name}"
        ))
    })?;

    let format_code = (format_byte & 0b1111_1100) >> 2;
    let length_bytes = format_byte & 0b0000_0011;

    pos += 1;

    let mut length = 0usize;
    for _ in 0..length_bytes {
        let byte = *data.get(pos).ok_or_else(|| {
            Error::index(format!(
                "Decoding position {pos} out of range for {type_name}"
            ))
        })?;
        length = (length << 8) + usize::from(byte);
        pos += 1;
    }

    if let Some(expected) = expected_format {
        if expected != format_code {
            return Err(Error::value(format!(
                "Decoding data for {type_name} ({expected}) has invalid format {format_code}"
            )));
        }
    }

    Ok((pos, format_code, length))
}

/// Convert a value like Python's `int()` would.
pub(crate) fn py_int(value: &Value) -> Result<i128> {
    match value {
        Value::Bool(b) => Ok(i128::from(*b)),
        Value::Int(i) => Ok(*i),
        Value::Float(f) => {
            if f.is_finite() {
                #[allow(clippy::cast_possible_truncation)]
                Ok(f.trunc() as i128)
            } else {
                Err(Error::value(format!("cannot convert float {f} to integer")))
            }
        }
        Value::Str(s) => s
            .trim()
            .replace('_', "")
            .parse::<i128>()
            .map_err(|_| Error::value(format!("invalid literal for int(): '{s}'"))),
        Value::Bytes(b) => {
            let s = String::from_utf8_lossy(b).to_string();
            py_int(&Value::Str(s))
        }
        Value::Var(var) => py_int(&var.get()),
        other => Err(Error::typ(format!(
            "int() argument must be a number, not '{}'",
            other.type_name()
        ))),
    }
}

/// Convert a value like Python's `float()` would.
pub(crate) fn py_float(value: &Value) -> Result<f64> {
    match value {
        Value::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
        #[allow(clippy::cast_precision_loss)]
        Value::Int(i) => Ok(*i as f64),
        Value::Float(f) => Ok(*f),
        Value::Str(s) => {
            let trimmed = s.trim().to_lowercase();
            match trimmed.as_str() {
                "inf" | "+inf" | "infinity" => Ok(f64::INFINITY),
                "-inf" | "-infinity" => Ok(f64::NEG_INFINITY),
                "nan" => Ok(f64::NAN),
                _ => trimmed
                    .parse::<f64>()
                    .map_err(|_| Error::value(format!("could not convert string to float: '{s}'"))),
            }
        }
        Value::Bytes(b) => {
            let s = String::from_utf8_lossy(b).to_string();
            py_float(&Value::Str(s))
        }
        Value::Var(var) => py_float(&var.get()),
        other => Err(Error::typ(format!(
            "float() argument must be a string or a number, not '{}'",
            other.type_name()
        ))),
    }
}
