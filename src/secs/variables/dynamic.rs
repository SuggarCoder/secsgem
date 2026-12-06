//! Dynamic SECS variable with interchangeable type.

use std::fmt;

use super::{decode_item_header, Array, DataFormat, VarType, Variable, DEFAULT_MATCH_ORDER};
use crate::secs::Value;
use crate::{Error, Result};

/// Variable with interchangeable type.
#[derive(Clone, Debug)]
pub struct Dynamic {
    types: Vec<VarType>,
    count: i64,
    value: Option<Box<Variable>>,
}

impl Dynamic {
    /// Create a dynamic variable allowing the types (empty = all types) with a maximum item count.
    pub fn new(types: Vec<VarType>, count: i64) -> Self {
        Self {
            types,
            count,
            value: None,
        }
    }

    /// Get the allowed types.
    pub fn types(&self) -> &[VarType] {
        &self.types
    }

    /// Get the maximum item count (-1 = unlimited).
    pub fn count(&self) -> i64 {
        self.count
    }

    /// Get the contained variable.
    pub fn value(&self) -> Option<&Variable> {
        self.value.as_deref()
    }

    /// Get the contained variable mutably.
    pub fn value_mut(&mut self) -> Option<&mut Variable> {
        self.value.as_deref_mut()
    }

    /// Take the contained variable.
    pub fn into_inner(self) -> Option<Variable> {
        self.value.map(|v| *v)
    }

    /// Number of items of the contained variable.
    pub fn len(&self) -> usize {
        self.value.as_ref().map_or(0, |v| v.len())
    }

    /// Check if the contained variable has no items.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn type_supported(&self, typ: VarType) -> bool {
        self.types.is_empty() || self.types.contains(&typ)
    }

    fn create(&self, typ: VarType) -> Variable {
        match typ {
            VarType::Array => Variable::Array(Array::new(DataFormat::any_value(), -1)),
            other => other.create(self.count),
        }
    }

    fn match_type(&self, value: &Value) -> Option<VarType> {
        let types: &[VarType] = if self.types.is_empty() {
            &DEFAULT_MATCH_ORDER
        } else {
            &self.types
        };

        types
            .iter()
            .find(|typ| typ.is_preferred(value) && self.create(**typ).supports_value(value))
            .or_else(|| {
                types
                    .iter()
                    .find(|typ| self.create(**typ).supports_value(value))
            })
            .copied()
    }

    /// Check if the variable supports a value.
    pub fn supports_value(&self, value: &Value) -> bool {
        match value {
            Value::Var(var) => var.var_type().is_some_and(|t| self.type_supported(t)),
            other => self.match_type(other).is_some(),
        }
    }

    fn allowed_names(&self) -> String {
        format!(
            "[{}]",
            self.types
                .iter()
                .map(|t| t.name())
                .collect::<Vec<_>>()
                .join(", ")
        )
    }

    /// Set the value.
    ///
    /// A typed variable is taken over as is (if its type is allowed), other values are matched against the
    /// allowed types.
    pub fn set(&mut self, value: impl Into<Value>) -> Result<()> {
        match value.into() {
            Value::Var(var) => {
                let var = match *var {
                    Variable::Dynamic(d) => match d.into_inner() {
                        Some(inner) => inner,
                        None => {
                            return Err(Error::value("Can't set value from empty dynamic variable"))
                        }
                    },
                    other => other,
                };

                let typ = var
                    .var_type()
                    .ok_or_else(|| Error::value("Unsupported variable"))?;
                if !self.type_supported(typ) {
                    return Err(Error::value(format!(
                        "Unsupported type {} for this instance of Dynamic, allowed {}",
                        var.type_name(),
                        self.allowed_names()
                    )));
                }
                self.value = Some(Box::new(var));
            }
            value => {
                let typ = self.match_type(&value).ok_or_else(|| {
                    Error::value(format!(
                        "Value \"{value}\" of type {} not valid for SecsDynamic with {}",
                        value.type_name(),
                        self.allowed_names()
                    ))
                })?;

                let mut var = self.create(typ);
                var.set(value)?;
                self.value = Some(Box::new(var));
            }
        }
        Ok(())
    }

    /// Get the value of the contained variable.
    pub fn get(&self) -> Value {
        self.value.as_ref().map_or(Value::None, |v| v.get())
    }

    /// Encode the contained variable.
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.value
            .as_ref()
            .ok_or_else(|| Error::value("Can't encode empty dynamic variable"))?
            .encode()
    }

    /// Decode data into the variable, choosing the type from the item header.
    pub fn decode(&mut self, data: &[u8], start: usize) -> Result<usize> {
        let (_, format_code, _) = decode_item_header(data, start, None, "Dynamic")?;

        let typ = VarType::from_format_code(format_code)
            .filter(|t| self.type_supported(*t))
            .ok_or_else(|| {
                Error::value(format!(
                    "Unsupported format {format_code} for this instance of Dynamic, allowed {}",
                    self.allowed_names()
                ))
            })?;

        let mut var = self.create(typ);
        let pos = var.decode(data, start)?;
        self.value = Some(Box::new(var));
        Ok(pos)
    }
}

impl fmt::Display for Dynamic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.value {
            Some(value) => value.fmt(f),
            None => write!(f, "None"),
        }
    }
}
