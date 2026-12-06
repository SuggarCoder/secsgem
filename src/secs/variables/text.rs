//! Text SECS variables (A and J).

use std::fmt;

use super::{decode_item_header, encode_item_header, VarType};
use crate::common::codec_jis_x_0201;
use crate::secs::value::format_float;
use crate::secs::Value;
use crate::{Error, Result};

/// Kind of text variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextKind {
    /// ASCII/latin-1 string (A)
    String,
    /// JIS-8 string (J)
    Jis8,
}

impl TextKind {
    fn var_type(self) -> VarType {
        match self {
            TextKind::String => VarType::String,
            TextKind::Jis8 => VarType::Jis8,
        }
    }

    fn encode_str(self, text: &str) -> Result<Vec<u8>> {
        match self {
            TextKind::String => text
                .chars()
                .enumerate()
                .map(|(pos, ch)| {
                    u8::try_from(u32::from(ch)).map_err(|_| {
                        Error::Value(format!(
                            "'latin-1' codec can't encode character {ch:?} in position {pos}"
                        ))
                    })
                })
                .collect(),
            TextKind::Jis8 => codec_jis_x_0201::encode(text),
        }
    }

    fn decode_bytes(self, data: &[u8]) -> String {
        match self {
            TextKind::String => data.iter().map(|b| char::from(*b)).collect(),
            TextKind::Jis8 => codec_jis_x_0201::decode(data),
        }
    }

    fn is_control(self, ch: char) -> bool {
        let code = u32::from(ch);
        match self {
            TextKind::String => code < 0x20 || (0x7F..0x100).contains(&code),
            TextKind::Jis8 => code < 0x20 || (0x7F..=0x9F).contains(&code) || code == 0xAD,
        }
    }
}

/// Text variable.
#[derive(Clone, Debug)]
pub struct Text {
    kind: TextKind,
    value: String,
    count: i64,
}

impl Text {
    /// Create a new empty text variable with a maximum length (-1 = unlimited).
    pub fn new(kind: TextKind, count: i64) -> Self {
        Self {
            kind,
            value: String::new(),
            count,
        }
    }

    /// Get the text kind.
    pub fn kind(&self) -> TextKind {
        self.kind
    }

    /// Get the variable type.
    pub fn var_type(&self) -> VarType {
        self.kind.var_type()
    }

    /// Get the maximum length (-1 = unlimited).
    pub fn count(&self) -> i64 {
        self.count
    }

    /// Get the text value.
    pub fn value(&self) -> &str {
        &self.value
    }

    /// Length in characters.
    pub fn len(&self) -> usize {
        self.value.chars().count()
    }

    /// Check if the text is empty.
    pub fn is_empty(&self) -> bool {
        self.value.is_empty()
    }

    fn too_long(&self, len: usize) -> bool {
        self.count > 0 && (self.count as usize) < len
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
            Value::Bool(_) | Value::Int(_) | Value::Float(_) => {
                !self.too_long(number_to_string(value).chars().count())
            }
            Value::Str(s) => !self.too_long(s.chars().count()) && self.kind.encode_str(s).is_ok(),
            _ => false,
        }
    }

    /// Set the value.
    pub fn set(&mut self, value: impl Into<Value>) -> Result<()> {
        let value = value.into();
        let text = match &value {
            Value::None => {
                return Err(Error::value(format!(
                    "{} can't be None",
                    self.kind.var_type().name()
                )))
            }
            Value::Bytes(bytes) => self.kind.decode_bytes(bytes),
            Value::List(items) => {
                let bytes = items
                    .iter()
                    .map(|item| match item {
                        Value::Bool(b) => Ok(u8::from(*b)),
                        Value::Int(i) => u8::try_from(*i)
                            .map_err(|_| Error::value("bytes must be in range(0, 256)")),
                        other => Err(Error::typ(format!(
                            "'{}' object cannot be interpreted as an integer",
                            other.type_name()
                        ))),
                    })
                    .collect::<Result<Vec<u8>>>()?;
                self.kind.decode_bytes(&bytes)
            }
            Value::Bool(_) | Value::Int(_) | Value::Float(_) => number_to_string(&value),
            Value::Str(s) => {
                self.kind.encode_str(s)?;
                s.clone()
            }
            other => {
                return Err(Error::typ(format!(
                    "Unsupported type {} for {}",
                    other.type_name(),
                    self.kind.var_type().name()
                )))
            }
        };

        let len = text.chars().count();
        if self.too_long(len) {
            return Err(Error::value(format!(
                "Value longer than {} chars ({len} chars)",
                self.count
            )));
        }

        self.value = text;
        Ok(())
    }

    /// Get the value.
    pub fn get(&self) -> Value {
        Value::Str(self.value.clone())
    }

    /// Encode the variable.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let encoded = self.kind.encode_str(&self.value)?;
        let mut result = encode_item_header(
            self.kind.var_type().format_code(),
            encoded.len(),
            self.var_type().name(),
        )?;
        result.extend_from_slice(&encoded);
        Ok(result)
    }

    /// Decode data into the variable.
    pub fn decode(&mut self, data: &[u8], start: usize) -> Result<usize> {
        let name = self.var_type().name();
        let (pos, _, length) =
            decode_item_header(data, start, Some(self.kind.var_type().format_code()), name)?;

        let end = (pos + length).min(data.len());
        let text = if length > 0 {
            self.kind.decode_bytes(&data[pos..end])
        } else {
            String::new()
        };

        self.set(Value::Str(text))?;

        Ok(pos + length)
    }
}

fn number_to_string(value: &Value) -> String {
    match value {
        Value::Bool(b) => if *b { "True" } else { "False" }.to_string(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => format_float(*f),
        _ => String::new(),
    }
}

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let code = self.kind.var_type().text_code();
        if self.value.is_empty() {
            return write!(f, "<{code}>");
        }

        let mut data = String::new();
        let mut last_char_printable = false;

        for ch in self.value.chars() {
            if self.kind.is_control(ch) {
                if last_char_printable {
                    data.push_str(&format!("\" 0x{:x}", u32::from(ch)));
                } else {
                    data.push_str(&format!(" 0x{:x}", u32::from(ch)));
                }
                last_char_printable = false;
            } else {
                if !last_char_printable {
                    data.push_str(" \"");
                }
                data.push(ch);
                last_char_printable = true;
            }
        }

        if last_char_printable {
            data.push('"');
        }

        write!(f, "<{code}{data}>")
    }
}
