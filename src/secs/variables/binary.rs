//! Binary SECS variable (B).

use std::fmt;

use super::{decode_item_header, encode_item_header, VarType};
use crate::secs::Value;
use crate::{Error, Result};

/// Binary variable.
#[derive(Clone, Debug, Default)]
pub struct Binary {
    value: Vec<u8>,
    count: i64,
}

impl Binary {
    /// Create a new empty binary variable with a maximum length (-1 = unlimited).
    pub fn new(count: i64) -> Self {
        Self {
            value: Vec::new(),
            count,
        }
    }

    /// Get the maximum length (-1 = unlimited).
    pub fn count(&self) -> i64 {
        self.count
    }

    /// Get the raw bytes.
    pub fn bytes(&self) -> &[u8] {
        &self.value
    }

    /// Number of bytes.
    pub fn len(&self) -> usize {
        self.value.len()
    }

    /// Check if there are no bytes.
    pub fn is_empty(&self) -> bool {
        self.value.is_empty()
    }

    fn too_long(&self, len: usize) -> bool {
        self.count > 0 && (self.count as usize) < len
    }

    /// Get a byte by index.
    ///
    /// Bytes within the maximum count but beyond the current length read as 0.
    pub fn item(&self, index: usize) -> Option<Value> {
        if self.count >= 0 && index as i64 >= self.count {
            return None;
        }
        Some(Value::Int(i128::from(
            self.value.get(index).copied().unwrap_or(0),
        )))
    }

    /// Set a byte by index, extending the data with zeros if required.
    pub fn set_item(&mut self, index: usize, value: u8) -> Result<()> {
        if self.count >= 0 && index as i64 >= self.count {
            return Err(Error::index(format!(
                "Index {index} out of bounds ({})",
                self.count
            )));
        }
        if index >= self.value.len() {
            self.value.resize(index + 1, 0);
        }
        self.value[index] = value;
        Ok(())
    }

    fn check_single_item(value: &Value) -> bool {
        match value {
            Value::Bool(_) => true,
            Value::Int(i) => (0..=255).contains(i),
            _ => false,
        }
    }

    /// Check if the variable supports a value.
    pub fn supports_value(&self, value: &Value) -> bool {
        match value {
            Value::List(items) => {
                !self.too_long(items.len()) && items.iter().all(Self::check_single_item)
            }
            Value::Bytes(bytes) => !self.too_long(bytes.len()),
            Value::Str(s) => !self.too_long(s.chars().count()) && s.is_ascii(),
            other => Self::check_single_item(other),
        }
    }

    /// Set the value.
    pub fn set(&mut self, value: impl Into<Value>) -> Result<()> {
        let value = value.into();
        let bytes = match value {
            Value::None => return Ok(()),
            Value::Bytes(bytes) => bytes,
            Value::Str(s) => {
                if !s.is_ascii() {
                    return Err(Error::value(format!("'ascii' codec can't encode '{s}'")));
                }
                s.into_bytes()
            }
            Value::List(items) => items
                .iter()
                .map(|item| match item {
                    Value::Bool(b) => Ok(u8::from(*b)),
                    Value::Int(i) => {
                        u8::try_from(*i).map_err(|_| Error::value("byte must be in range(0, 256)"))
                    }
                    other => Err(Error::typ(format!(
                        "'{}' object cannot be interpreted as an integer",
                        other.type_name()
                    ))),
                })
                .collect::<Result<Vec<u8>>>()?,
            Value::Bool(b) => vec![u8::from(b)],
            Value::Int(i) => {
                vec![u8::try_from(i).map_err(|_| {
                    Error::value(format!("Value {i} of type int is out of range for Binary"))
                })?]
            }
            other => {
                return Err(Error::typ(format!(
                    "Unsupported type {} for Binary",
                    other.type_name()
                )))
            }
        };

        if self.too_long(bytes.len()) {
            return Err(Error::value(format!(
                "Value longer than {} chars ({} chars)",
                self.count,
                bytes.len()
            )));
        }

        self.value = bytes;
        Ok(())
    }

    /// Get the value (a single integer if only one byte is present, otherwise bytes).
    pub fn get(&self) -> Value {
        if self.value.len() == 1 {
            return Value::Int(i128::from(self.value[0]));
        }
        Value::Bytes(self.value.clone())
    }

    pub(crate) fn get_bytes_value(&self) -> Value {
        Value::Bytes(self.value.clone())
    }

    /// Encode the variable.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut result =
            encode_item_header(VarType::Binary.format_code(), self.value.len(), "Binary")?;
        result.extend_from_slice(&self.value);
        Ok(result)
    }

    /// Decode data into the variable.
    pub fn decode(&mut self, data: &[u8], start: usize) -> Result<usize> {
        let (pos, _, length) =
            decode_item_header(data, start, Some(VarType::Binary.format_code()), "Binary")?;

        let end = (pos + length).min(data.len());
        let bytes = data.get(pos..end).unwrap_or_default().to_vec();
        self.set(Value::Bytes(bytes))?;

        Ok(pos + length)
    }
}

impl fmt::Display for Binary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.value.is_empty() {
            return write!(f, "<B>");
        }
        let data = self
            .value
            .iter()
            .map(|c| format!("0x{c:x}"))
            .collect::<Vec<_>>()
            .join(" ");
        write!(f, "<B {data}>")
    }
}
