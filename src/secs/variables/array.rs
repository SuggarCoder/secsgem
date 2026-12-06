//! Array SECS variable (list with items of same type).

use std::fmt;

use super::list::format_list_items;
use super::{decode_item_header, encode_item_header, DataFormat, VarType, Variable};
use crate::secs::Value;
use crate::{Error, Result};

/// Array variable (list with items of the same format).
#[derive(Clone, Debug)]
pub struct Array {
    item_format: DataFormat,
    name: String,
    count: i64,
    items: Vec<Variable>,
}

impl Array {
    /// Create an array for an item format with a fixed item count (-1 = any).
    pub fn new(item_format: DataFormat, count: i64) -> Self {
        let name = match &item_format {
            DataFormat::List {
                name: Some(name), ..
            } => name.clone(),
            DataFormat::Item(spec) => spec.name.clone(),
            _ => "DATA".to_string(),
        };
        Self {
            item_format,
            name,
            count,
            items: Vec::new(),
        }
    }

    /// Get the array name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Get the item format.
    pub fn item_format(&self) -> &DataFormat {
        &self.item_format
    }

    /// Get the items.
    pub fn items(&self) -> &[Variable] {
        &self.items
    }

    /// Number of items.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Check if there are no items.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Get an item by index.
    pub fn at(&self, index: usize) -> Option<&Variable> {
        self.items.get(index)
    }

    /// Get a mutable item by index.
    pub fn at_mut(&mut self, index: usize) -> Option<&mut Variable> {
        self.items.get_mut(index)
    }

    /// Append a new item with a value.
    pub fn append(&mut self, value: impl Into<Value>) -> Result<()> {
        let mut item = self.item_format.generate();
        item.set(value)?;
        self.items.push(item);
        Ok(())
    }

    /// Check if the variable supports a value.
    pub fn supports_value(&self, value: &Value) -> bool {
        match value {
            Value::List(items) => {
                if self.count >= 0 && items.len() as i64 != self.count {
                    return false;
                }
                let template = self.item_format.generate();
                items.iter().all(|item| match item {
                    Value::Var(_) => true,
                    other => template.supports_value(other),
                })
            }
            _ => false,
        }
    }

    /// Set the value from a list.
    pub fn set(&mut self, value: impl Into<Value>) -> Result<()> {
        let Value::List(values) = value.into() else {
            return Err(Error::typ("Invalid value type for Array, list expected"));
        };

        if self.count >= 0 && values.len() as i64 != self.count {
            return Err(Error::value(format!(
                "Value has invalid field count (expected: {}, actual: {})",
                self.count,
                values.len()
            )));
        }

        let mut items = Vec::with_capacity(values.len());
        for value in values {
            let mut item = self.item_format.generate();
            item.set(value)?;
            items.push(item);
        }
        self.items = items;
        Ok(())
    }

    /// Get the value as list.
    pub fn get(&self) -> Value {
        Value::List(self.items.iter().map(Variable::get).collect())
    }

    /// Encode the variable.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut result =
            encode_item_header(VarType::Array.format_code(), self.items.len(), "Array")?;
        for item in &self.items {
            result.extend(item.encode()?);
        }
        Ok(result)
    }

    /// Decode data into the variable.
    pub fn decode(&mut self, data: &[u8], start: usize) -> Result<usize> {
        let (mut pos, _, length) =
            decode_item_header(data, start, Some(VarType::Array.format_code()), "Array")?;

        let mut items = Vec::with_capacity(length.min(1024));
        for _ in 0..length {
            let mut item = self.item_format.generate();
            pos = item.decode(data, pos)?;
            items.push(item);
        }
        self.items = items;

        Ok(pos)
    }
}

impl fmt::Display for Array {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        format_list_items(f, self.items.iter())
    }
}
