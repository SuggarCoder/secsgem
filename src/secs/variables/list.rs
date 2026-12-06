//! List SECS variable with named fields of different types.

use std::fmt;

use super::{decode_item_header, encode_item_header, DataFormat, VarType, Variable};
use crate::common::helpers::indent_block;
use crate::secs::Value;
use crate::{Error, Result};

/// List variable with named fields.
#[derive(Clone, Debug)]
pub struct List {
    name: String,
    names: Vec<String>,
    values: Vec<Variable>,
}

impl List {
    /// Create a list for the field formats.
    pub fn new(name: Option<&str>, items: &[DataFormat]) -> Self {
        Self {
            name: name.unwrap_or("DATA").to_string(),
            names: items.iter().map(DataFormat::name).collect(),
            values: items.iter().map(DataFormat::generate).collect(),
        }
    }

    /// Create a list from named variables.
    pub fn from_fields(name: &str, fields: Vec<(String, Variable)>) -> Self {
        let (names, values) = fields.into_iter().unzip();
        Self {
            name: name.to_string(),
            names,
            values,
        }
    }

    /// Get the list name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Get the field names.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// Get the field variables.
    pub fn values(&self) -> &[Variable] {
        &self.values
    }

    /// Number of fields.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Check if there are no fields.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Get a field by name.
    pub fn field(&self, name: &str) -> Option<&Variable> {
        self.names
            .iter()
            .position(|n| n == name)
            .map(|i| &self.values[i])
    }

    /// Get a mutable field by name.
    pub fn field_mut(&mut self, name: &str) -> Option<&mut Variable> {
        self.names
            .iter()
            .position(|n| n == name)
            .map(move |i| &mut self.values[i])
    }

    /// Get a field by index.
    pub fn at(&self, index: usize) -> Option<&Variable> {
        self.values.get(index)
    }

    /// Get a mutable field by index.
    pub fn at_mut(&mut self, index: usize) -> Option<&mut Variable> {
        self.values.get_mut(index)
    }

    /// Check if the variable supports a value.
    pub fn supports_value(&self, value: &Value) -> bool {
        match value {
            Value::Dict(items) => items.iter().all(|(key, item)| {
                self.field(key)
                    .is_some_and(|field| field.supports_value(item))
            }),
            Value::List(items) => {
                items.len() <= self.values.len()
                    && items
                        .iter()
                        .zip(self.values.iter())
                        .all(|(item, field)| field.supports_value(item))
            }
            _ => false,
        }
    }

    /// Set the value from a dictionary (by field name) or a list (by field index).
    pub fn set(&mut self, value: impl Into<Value>) -> Result<()> {
        match value.into() {
            Value::Dict(items) => {
                for (key, item) in items {
                    self.field_mut(&key)
                        .ok_or_else(|| Error::key(key.clone()))?
                        .set(item)?;
                }
                Ok(())
            }
            Value::List(items) => {
                if items.len() > self.values.len() {
                    return Err(Error::value(format!(
                        "Value has invalid field count (expected: {}, actual: {})",
                        self.values.len(),
                        items.len()
                    )));
                }
                for (field, item) in self.values.iter_mut().zip(items) {
                    field.set(item)?;
                }
                Ok(())
            }
            other => Err(Error::typ(format!(
                "Invalid value type {} for List",
                other.type_name()
            ))),
        }
    }

    /// Get the value as dictionary.
    pub fn get(&self) -> Value {
        Value::Dict(
            self.names
                .iter()
                .zip(self.values.iter())
                .map(|(name, value)| (name.clone(), value.get()))
                .collect(),
        )
    }

    /// Encode the variable.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut result =
            encode_item_header(VarType::Array.format_code(), self.values.len(), "List")?;
        for value in &self.values {
            result.extend(value.encode()?);
        }
        Ok(result)
    }

    /// Decode data into the variable.
    pub fn decode(&mut self, data: &[u8], start: usize) -> Result<usize> {
        let (mut pos, _, length) =
            decode_item_header(data, start, Some(VarType::Array.format_code()), "List")?;

        for index in 0..length {
            let field = self
                .values
                .get_mut(index)
                .ok_or_else(|| Error::index(format!("list index {index} out of range")))?;
            pos = field.decode(data, pos)?;
        }

        Ok(pos)
    }
}

pub(crate) fn format_list_items<'a>(
    f: &mut fmt::Formatter<'_>,
    items: impl ExactSizeIterator<Item = &'a Variable>,
) -> fmt::Result {
    if items.len() == 0 {
        return write!(f, "<L>");
    }

    let count = items.len();
    let mut data = String::new();
    for item in items {
        data.push_str(&indent_block(&item.to_string(), 2));
        data.push('\n');
    }

    write!(f, "<L [{count}]\n{data}\n>")
}

impl fmt::Display for List {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        format_list_items(f, self.values.iter())
    }
}
