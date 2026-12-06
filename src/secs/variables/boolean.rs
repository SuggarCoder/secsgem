//! Boolean SECS variable (BOOLEAN).

use std::fmt;

use super::{decode_item_header, encode_item_header, VarType};
use crate::secs::Value;
use crate::{Error, Result};

const TRUE_STRINGS: [&str; 2] = ["TRUE", "YES"];
const FALSE_STRINGS: [&str; 2] = ["FALSE", "NO"];

/// Boolean variable.
#[derive(Clone, Debug, Default)]
pub struct Boolean {
    value: Vec<bool>,
    count: i64,
}

impl Boolean {
    /// Create a new empty boolean variable with a maximum item count (-1 = unlimited).
    pub fn new(count: i64) -> Self {
        Self {
            value: Vec::new(),
            count,
        }
    }

    /// Get the maximum item count (-1 = unlimited).
    pub fn count(&self) -> i64 {
        self.count
    }

    /// Get the values.
    pub fn values(&self) -> &[bool] {
        &self.value
    }

    /// Number of values.
    pub fn len(&self) -> usize {
        self.value.len()
    }

    /// Check if there are no values.
    pub fn is_empty(&self) -> bool {
        self.value.is_empty()
    }

    /// Set an item by index.
    pub fn set_item(&mut self, index: usize, value: bool) -> Result<()> {
        let item = self
            .value
            .get_mut(index)
            .ok_or_else(|| Error::index(format!("list assignment index {index} out of range")))?;
        *item = value;
        Ok(())
    }

    fn too_long(&self, len: usize) -> bool {
        self.count > 0 && (self.count as usize) < len
    }

    fn check_single_item(value: &Value) -> bool {
        match value {
            Value::Bool(_) => true,
            Value::Int(i) => (0..=1).contains(i),
            Value::Str(s) => {
                let upper = s.to_uppercase();
                TRUE_STRINGS.contains(&upper.as_str()) || FALSE_STRINGS.contains(&upper.as_str())
            }
            _ => false,
        }
    }

    /// Check if the variable supports a value.
    pub fn supports_value(&self, value: &Value) -> bool {
        match value {
            Value::List(items) => {
                !self.too_long(items.len()) && items.iter().all(Self::check_single_item)
            }
            Value::Bytes(bytes) => !self.too_long(bytes.len()) && bytes.iter().all(|b| *b <= 1),
            other => Self::check_single_item(other),
        }
    }

    fn convert_single_item(value: &Value) -> Result<bool> {
        match value {
            Value::Bool(b) => Ok(*b),
            Value::Int(i) => match i {
                0 => Ok(false),
                1 => Ok(true),
                _ => Err(Error::value(format!("Value {i} out of bounds"))),
            },
            Value::Str(s) => {
                let upper = s.to_uppercase();
                if TRUE_STRINGS.contains(&upper.as_str()) {
                    Ok(true)
                } else if FALSE_STRINGS.contains(&upper.as_str()) {
                    Ok(false)
                } else {
                    Err(Error::value(format!("Value {s} out of bounds")))
                }
            }
            other => Err(Error::value(format!("Can't convert value {other}"))),
        }
    }

    fn check_length(&self, len: usize) -> Result<()> {
        if self.count >= 0 && (self.count as usize) < len {
            return Err(Error::value(format!(
                "Value longer than {} chars",
                self.count
            )));
        }
        Ok(())
    }

    /// Set the value.
    pub fn set(&mut self, value: impl Into<Value>) -> Result<()> {
        let value = value.into();
        match &value {
            Value::List(items) => {
                self.check_length(items.len())?;
                self.value = items
                    .iter()
                    .map(Self::convert_single_item)
                    .collect::<Result<Vec<_>>>()?;
            }
            Value::Bytes(bytes) => {
                self.check_length(bytes.len())?;
                self.value = bytes
                    .iter()
                    .map(|b| match b {
                        0 => Ok(false),
                        1 => Ok(true),
                        _ => Err(Error::value(format!("Value {b} out of bounds"))),
                    })
                    .collect::<Result<Vec<_>>>()?;
            }
            other => self.value = vec![Self::convert_single_item(other)?],
        }
        Ok(())
    }

    /// Get the value (a single bool if only one value is present, otherwise a list).
    pub fn get(&self) -> Value {
        if self.value.len() == 1 {
            return Value::Bool(self.value[0]);
        }
        Value::List(self.value.iter().map(|b| Value::Bool(*b)).collect())
    }

    /// Encode the variable.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut result =
            encode_item_header(VarType::Boolean.format_code(), self.value.len(), "Boolean")?;
        result.extend(self.value.iter().map(|b| u8::from(*b)));
        Ok(result)
    }

    /// Decode data into the variable.
    pub fn decode(&mut self, data: &[u8], start: usize) -> Result<usize> {
        let (mut pos, _, length) =
            decode_item_header(data, start, Some(VarType::Boolean.format_code()), "Boolean")?;

        let mut result = Vec::with_capacity(length);
        for _ in 0..length {
            let byte = data.get(pos).ok_or_else(|| {
                Error::index(format!("Decoding position {pos} out of range for Boolean"))
            })?;
            result.push(Value::Bool(*byte != 0));
            pos += 1;
        }

        self.set(Value::List(result))?;

        Ok(pos)
    }
}

impl fmt::Display for Boolean {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.value.is_empty() {
            return write!(f, "<BOOLEAN>");
        }
        let data = self
            .value
            .iter()
            .map(|b| if *b { "True" } else { "False" })
            .collect::<Vec<_>>()
            .join(" ");
        write!(f, "<BOOLEAN {data} >")
    }
}
