//! Numeric SECS variables (I1, I2, I4, I8, U1, U2, U4, U8, F4, F8).

use std::fmt;

use super::{decode_item_header, encode_item_header, py_float, py_int, VarType};
use crate::secs::value::format_float;
use crate::secs::Value;
use crate::{Error, Result};

/// Kind of numeric variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NumKind {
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

impl NumKind {
    /// Get the variable type for this kind.
    pub fn var_type(self) -> VarType {
        match self {
            NumKind::I1 => VarType::I1,
            NumKind::I2 => VarType::I2,
            NumKind::I4 => VarType::I4,
            NumKind::I8 => VarType::I8,
            NumKind::U1 => VarType::U1,
            NumKind::U2 => VarType::U2,
            NumKind::U4 => VarType::U4,
            NumKind::U8 => VarType::U8,
            NumKind::F4 => VarType::F4,
            NumKind::F8 => VarType::F8,
        }
    }

    /// Check if this is a floating point kind.
    pub fn is_float(self) -> bool {
        matches!(self, NumKind::F4 | NumKind::F8)
    }

    /// Number of bytes per item.
    pub fn byte_size(self) -> usize {
        match self {
            NumKind::I1 | NumKind::U1 => 1,
            NumKind::I2 | NumKind::U2 => 2,
            NumKind::I4 | NumKind::U4 | NumKind::F4 => 4,
            NumKind::I8 | NumKind::U8 | NumKind::F8 => 8,
        }
    }

    fn int_range(self) -> (i128, i128) {
        match self {
            NumKind::I1 => (i128::from(i8::MIN), i128::from(i8::MAX)),
            NumKind::I2 => (i128::from(i16::MIN), i128::from(i16::MAX)),
            NumKind::I4 => (i128::from(i32::MIN), i128::from(i32::MAX)),
            NumKind::I8 => (i128::from(i64::MIN), i128::from(i64::MAX)),
            NumKind::U1 => (0, i128::from(u8::MAX)),
            NumKind::U2 => (0, i128::from(u16::MAX)),
            NumKind::U4 => (0, i128::from(u32::MAX)),
            NumKind::U8 => (0, i128::from(u64::MAX)),
            NumKind::F4 | NumKind::F8 => (i128::MIN, i128::MAX),
        }
    }

    fn float_range(self) -> (f64, f64) {
        match self {
            NumKind::F4 => (-3.40282e38, 3.40282e38),
            NumKind::F8 => (-1.79769e308, 1.79769e308),
            #[allow(clippy::cast_precision_loss)]
            other => {
                let (min, max) = other.int_range();
                (min as f64, max as f64)
            }
        }
    }

    fn int_in_range(self, value: i128) -> bool {
        if self.is_float() {
            #[allow(clippy::cast_precision_loss)]
            return self.float_in_range(value as f64);
        }
        let (min, max) = self.int_range();
        (min..=max).contains(&value)
    }

    fn float_in_range(self, value: f64) -> bool {
        let (min, max) = self.float_range();
        !(value < min || value > max)
    }
}

/// Internal storage of numeric values.
#[derive(Clone, Debug, PartialEq)]
enum NumValues {
    Int(Vec<i128>),
    Float(Vec<f64>),
}

/// Numeric variable.
#[derive(Clone, Debug)]
pub struct Number {
    kind: NumKind,
    values: NumValues,
    count: i64,
}

impl Number {
    /// Create a new empty numeric variable with a maximum item count (-1 = unlimited).
    pub fn new(kind: NumKind, count: i64) -> Self {
        Self {
            kind,
            values: if kind.is_float() {
                NumValues::Float(Vec::new())
            } else {
                NumValues::Int(Vec::new())
            },
            count,
        }
    }

    /// Get the numeric kind.
    pub fn kind(&self) -> NumKind {
        self.kind
    }

    /// Get the variable type.
    pub fn var_type(&self) -> VarType {
        self.kind.var_type()
    }

    /// Get the maximum item count (-1 = unlimited).
    pub fn count(&self) -> i64 {
        self.count
    }

    /// Number of items.
    pub fn len(&self) -> usize {
        match &self.values {
            NumValues::Int(v) => v.len(),
            NumValues::Float(v) => v.len(),
        }
    }

    /// Check if there are no items.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Get an item by index.
    pub fn item(&self, index: usize) -> Option<Value> {
        match &self.values {
            NumValues::Int(v) => v.get(index).map(|i| Value::Int(*i)),
            NumValues::Float(v) => v.get(index).map(|f| Value::Float(*f)),
        }
    }

    /// Set an item by index.
    pub fn set_item(&mut self, index: usize, value: impl Into<Value>) -> Result<()> {
        let value = value.into();
        let len = self.len();
        if index >= len {
            return Err(Error::index(format!(
                "list assignment index {index} out of range"
            )));
        }
        let kind = self.kind;
        match &mut self.values {
            NumValues::Int(v) => {
                let converted = py_int(&value)?;
                if !kind.int_in_range(converted) {
                    return Err(Error::value(format!("Invalid value {converted}")));
                }
                v[index] = converted;
            }
            NumValues::Float(v) => {
                let converted = py_float(&value)?;
                if !kind.float_in_range(converted) {
                    return Err(Error::value(format!("Invalid value {converted}")));
                }
                v[index] = converted;
            }
        }
        Ok(())
    }

    /// Get the values as list value.
    pub fn list_value(&self) -> Value {
        match &self.values {
            NumValues::Int(v) => Value::List(v.iter().map(|i| Value::Int(*i)).collect()),
            NumValues::Float(v) => Value::List(v.iter().map(|f| Value::Float(*f)).collect()),
        }
    }

    /// Get the values as integers (floats are truncated).
    pub fn int_values(&self) -> Vec<i128> {
        match &self.values {
            NumValues::Int(v) => v.clone(),
            #[allow(clippy::cast_possible_truncation)]
            NumValues::Float(v) => v.iter().map(|f| *f as i128).collect(),
        }
    }

    /// Get the values as floats.
    pub fn float_values(&self) -> Vec<f64> {
        match &self.values {
            #[allow(clippy::cast_precision_loss)]
            NumValues::Int(v) => v.iter().map(|i| *i as f64).collect(),
            NumValues::Float(v) => v.clone(),
        }
    }

    fn check_single(&self, value: &Value) -> bool {
        match value {
            Value::Float(_) if !self.kind.is_float() => false,
            Value::Bool(_) => true,
            Value::Int(i) => self.kind.int_in_range(*i),
            Value::Float(f) => self.kind.float_in_range(*f),
            Value::Str(_) | Value::Bytes(_) => {
                if self.kind.is_float() {
                    py_float(value).is_ok_and(|f| self.kind.float_in_range(f))
                } else {
                    py_int(value).is_ok_and(|i| self.kind.int_in_range(i))
                }
            }
            _ => false,
        }
    }

    fn too_long(&self, len: usize) -> bool {
        self.count >= 0 && (self.count as usize) < len
    }

    /// Check if the variable supports a value.
    pub fn supports_value(&self, value: &Value) -> bool {
        match value {
            Value::List(items) => {
                !self.too_long(items.len()) && items.iter().all(|item| self.check_single(item))
            }
            Value::Bytes(bytes) => {
                !self.too_long(bytes.len())
                    && bytes.iter().all(|b| self.kind.int_in_range(i128::from(*b)))
            }
            other => self.check_single(other),
        }
    }

    fn convert_item(&self, value: &Value) -> Result<NumItem> {
        if self.kind.is_float() {
            let converted = py_float(value)?;
            if !self.kind.float_in_range(converted) {
                return Err(Error::value(format!("Invalid value {value}")));
            }
            Ok(NumItem::Float(converted))
        } else {
            let converted = py_int(value)?;
            if !self.kind.int_in_range(converted) {
                return Err(Error::value(format!("Invalid value {value}")));
            }
            Ok(NumItem::Int(converted))
        }
    }

    fn store(&mut self, items: Vec<NumItem>) {
        self.values = if self.kind.is_float() {
            NumValues::Float(
                items
                    .into_iter()
                    .map(|item| match item {
                        NumItem::Float(f) => f,
                        #[allow(clippy::cast_precision_loss)]
                        NumItem::Int(i) => i as f64,
                    })
                    .collect(),
            )
        } else {
            NumValues::Int(
                items
                    .into_iter()
                    .map(|item| match item {
                        NumItem::Int(i) => i,
                        #[allow(clippy::cast_possible_truncation)]
                        NumItem::Float(f) => f as i128,
                    })
                    .collect(),
            )
        };
    }

    /// Set the value.
    pub fn set(&mut self, value: impl Into<Value>) -> Result<()> {
        let value = value.into();

        if matches!(value, Value::Float(_)) && !self.kind.is_float() {
            return Err(Error::value(format!("Invalid value {value}")));
        }

        match &value {
            Value::List(items) => {
                if self.too_long(items.len()) {
                    return Err(Error::value(format!(
                        "Value longer than {} chars",
                        self.count
                    )));
                }
                let converted = items
                    .iter()
                    .map(|item| self.convert_item(item))
                    .collect::<Result<Vec<_>>>()?;
                self.store(converted);
            }
            Value::Bytes(bytes) => {
                if self.too_long(bytes.len()) {
                    return Err(Error::value(format!(
                        "Value longer than {} chars",
                        self.count
                    )));
                }
                let converted = bytes
                    .iter()
                    .map(|b| self.convert_item(&Value::Int(i128::from(*b))))
                    .collect::<Result<Vec<_>>>()?;
                self.store(converted);
            }
            Value::None => return Err(Error::typ("Can't set numeric value to None")),
            other => {
                let converted = self.convert_item(other)?;
                self.store(vec![converted]);
            }
        }

        Ok(())
    }

    /// Get the value (single item if only one item is present, otherwise a list).
    pub fn get(&self) -> Value {
        if self.len() == 1 {
            return self.item(0).expect("one item");
        }
        self.list_value()
    }

    /// Encode the variable.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let size = self.kind.byte_size();
        let mut result = encode_item_header(
            self.kind.var_type().format_code(),
            self.len() * size,
            self.var_type().name(),
        )?;

        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        match &self.values {
            NumValues::Int(values) => {
                for value in values {
                    match self.kind {
                        NumKind::I1 => result.extend_from_slice(&(*value as i8).to_be_bytes()),
                        NumKind::I2 => result.extend_from_slice(&(*value as i16).to_be_bytes()),
                        NumKind::I4 => result.extend_from_slice(&(*value as i32).to_be_bytes()),
                        NumKind::I8 => result.extend_from_slice(&(*value as i64).to_be_bytes()),
                        NumKind::U1 => result.extend_from_slice(&(*value as u8).to_be_bytes()),
                        NumKind::U2 => result.extend_from_slice(&(*value as u16).to_be_bytes()),
                        NumKind::U4 => result.extend_from_slice(&(*value as u32).to_be_bytes()),
                        NumKind::U8 => result.extend_from_slice(&(*value as u64).to_be_bytes()),
                        NumKind::F4 | NumKind::F8 => unreachable!(),
                    }
                }
            }
            NumValues::Float(values) => {
                for value in values {
                    match self.kind {
                        NumKind::F4 => result.extend_from_slice(&(*value as f32).to_be_bytes()),
                        NumKind::F8 => result.extend_from_slice(&value.to_be_bytes()),
                        _ => unreachable!(),
                    }
                }
            }
        }

        Ok(result)
    }

    /// Decode data into the variable.
    pub fn decode(&mut self, data: &[u8], start: usize) -> Result<usize> {
        let name = self.var_type().name();
        let (mut pos, _, length) =
            decode_item_header(data, start, Some(self.kind.var_type().format_code()), name)?;

        let size = self.kind.byte_size();
        let mut result = Vec::with_capacity(length / size);

        for _ in 0..(length / size) {
            let bytes = data.get(pos..pos + size).ok_or_else(|| {
                Error::value(format!(
                    "No enough data found for {name} with length {length} at position {start} "
                ))
            })?;

            let item = match self.kind {
                NumKind::I1 => Value::Int(i128::from(i8::from_be_bytes([bytes[0]]))),
                NumKind::I2 => Value::Int(i128::from(i16::from_be_bytes(
                    bytes.try_into().expect("2 bytes"),
                ))),
                NumKind::I4 => Value::Int(i128::from(i32::from_be_bytes(
                    bytes.try_into().expect("4 bytes"),
                ))),
                NumKind::I8 => Value::Int(i128::from(i64::from_be_bytes(
                    bytes.try_into().expect("8 bytes"),
                ))),
                NumKind::U1 => Value::Int(i128::from(bytes[0])),
                NumKind::U2 => Value::Int(i128::from(u16::from_be_bytes(
                    bytes.try_into().expect("2 bytes"),
                ))),
                NumKind::U4 => Value::Int(i128::from(u32::from_be_bytes(
                    bytes.try_into().expect("4 bytes"),
                ))),
                NumKind::U8 => Value::Int(i128::from(u64::from_be_bytes(
                    bytes.try_into().expect("8 bytes"),
                ))),
                NumKind::F4 => Value::Float(f64::from(f32::from_be_bytes(
                    bytes.try_into().expect("4 bytes"),
                ))),
                NumKind::F8 => Value::Float(f64::from_be_bytes(bytes.try_into().expect("8 bytes"))),
            };
            result.push(item);
            pos += size;
        }

        self.set(Value::List(result))?;

        Ok(pos)
    }
}

enum NumItem {
    Int(i128),
    Float(f64),
}

impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let code = self.kind.var_type().text_code();
        if self.is_empty() {
            return write!(f, "<{code}>");
        }

        let data = match &self.values {
            NumValues::Int(v) => v
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" "),
            NumValues::Float(v) => v
                .iter()
                .map(|x| format_float(*x))
                .collect::<Vec<_>>()
                .join(" "),
        };

        write!(f, "<{code} {data} >")
    }
}
