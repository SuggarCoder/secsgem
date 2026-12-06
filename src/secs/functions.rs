//! SECS streams and functions.
//!
//! Every predefined stream/function has a type `SecsSxxFyy` with constructors:
//!
//! ```
//! use secsgem::secs::functions::SecsS01F03;
//! use secsgem::vlist;
//!
//! let function = SecsS01F03::with(vlist![1, "1337", 12]).unwrap();
//! assert_eq!(
//!     function.to_string(),
//!     "S1F3 W\n  <L [3]\n    <U1 1 >\n    <A \"1337\">\n    <U1 12 >\n  > ."
//! );
//! ```

use std::fmt;
use std::sync::{Arc, LazyLock, RwLock};

use crate::common::helpers::indent_block;
use crate::secs::data_items::DataItems;
use crate::secs::sfdl;
use crate::secs::variables::{DataFormat, Variable};
use crate::secs::Value;
use crate::{Error, Result};

/// Static function definition as generated from `functions.yaml`.
#[derive(Debug)]
pub struct RawFunctionDef {
    /// stream number
    pub stream: u8,
    /// function number
    pub function: u8,
    /// function name
    pub name: &'static str,
    /// function mnemonic
    pub mnemonic: &'static str,
    /// can be sent to host
    pub to_host: bool,
    /// can be sent to equipment
    pub to_equipment: bool,
    /// function has a reply
    pub has_reply: bool,
    /// function requires a reply
    pub is_reply_required: bool,
    /// function can be multi block
    pub is_multi_block: bool,
    /// SFDL structure text
    pub structure: Option<&'static str>,
}

/// Definition of a stream/function.
#[derive(Clone, Debug, PartialEq)]
pub struct FunctionDef {
    /// stream number
    pub stream: u8,
    /// function number
    pub function: u8,
    /// function name
    pub name: String,
    /// function mnemonic
    pub mnemonic: String,
    /// can be sent to host
    pub to_host: bool,
    /// can be sent to equipment
    pub to_equipment: bool,
    /// function has a reply
    pub has_reply: bool,
    /// function requires a reply
    pub is_reply_required: bool,
    /// function can be multi block
    pub is_multi_block: bool,
    /// data structure (None for header only functions)
    pub data_format: Option<DataFormat>,
}

impl FunctionDef {
    /// Create a new function definition with a data format.
    pub fn new(stream: u8, function: u8, data_format: Option<DataFormat>) -> Self {
        Self {
            stream,
            function,
            name: String::new(),
            mnemonic: String::new(),
            to_host: true,
            to_equipment: true,
            has_reply: false,
            is_reply_required: false,
            is_multi_block: false,
            data_format,
        }
    }

    /// Create a new function definition with a structure in SFDL.
    pub fn from_sfdl(stream: u8, function: u8, structure: &str) -> Result<Self> {
        Self::from_sfdl_with(stream, function, structure, DataItems::predefined())
    }

    /// Create a new function definition with a structure in SFDL, using custom data items.
    pub fn from_sfdl_with(
        stream: u8,
        function: u8,
        structure: &str,
        data_items: &DataItems,
    ) -> Result<Self> {
        let format = sfdl::parse(structure, data_items)?;
        Ok(Self::new(stream, function, Some(format)))
    }

    /// Create the definition from the generated raw definition.
    pub fn from_raw(raw: &RawFunctionDef) -> Self {
        let data_format = raw.structure.map(|structure| {
            sfdl::parse(structure, DataItems::predefined()).unwrap_or_else(|err| {
                panic!(
                    "invalid structure for S{}F{}: {err}",
                    raw.stream, raw.function
                )
            })
        });

        Self {
            stream: raw.stream,
            function: raw.function,
            name: raw.name.to_string(),
            mnemonic: raw.mnemonic.to_string(),
            to_host: raw.to_host,
            to_equipment: raw.to_equipment,
            has_reply: raw.has_reply,
            is_reply_required: raw.is_reply_required,
            is_multi_block: raw.is_multi_block,
            data_format,
        }
    }

    /// Set the reply flags.
    pub fn with_reply(mut self, has_reply: bool, is_reply_required: bool) -> Self {
        self.has_reply = has_reply;
        self.is_reply_required = is_reply_required;
        self
    }

    /// Set the direction flags.
    pub fn with_direction(mut self, to_host: bool, to_equipment: bool) -> Self {
        self.to_host = to_host;
        self.to_equipment = to_equipment;
        self
    }

    /// Set the multi block flag.
    pub fn with_multi_block(mut self, is_multi_block: bool) -> Self {
        self.is_multi_block = is_multi_block;
        self
    }

    /// Set name and mnemonic.
    pub fn with_name(mut self, name: &str, mnemonic: &str) -> Self {
        self.name = name.to_string();
        self.mnemonic = mnemonic.to_string();
        self
    }

    /// Get the textual representation of the structure.
    pub fn get_format(&self) -> String {
        self.data_format
            .as_ref()
            .map_or_else(|| "Header only".to_string(), DataFormat::get_format)
    }

    /// Create an empty function instance.
    pub fn create(self: &Arc<Self>) -> StreamFunction {
        StreamFunction::new(self.clone())
    }

    /// Create a function instance with a value.
    pub fn create_with(self: &Arc<Self>, value: impl Into<Value>) -> Result<StreamFunction> {
        StreamFunction::with(self.clone(), value)
    }
}

impl fmt::Display for FunctionDef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.get_format())
    }
}

/// Instance of a stream/function with data.
#[derive(Clone, Debug)]
pub struct StreamFunction {
    def: Arc<FunctionDef>,
    data: Option<Variable>,
}

impl StreamFunction {
    /// Create an empty function instance for a definition.
    pub fn new(def: Arc<FunctionDef>) -> Self {
        let data = def.data_format.as_ref().map(DataFormat::generate);
        Self { def, data }
    }

    /// Create a function instance with a value.
    pub fn with(def: Arc<FunctionDef>, value: impl Into<Value>) -> Result<Self> {
        let mut function = Self::new(def);
        let value = value.into();
        if !value.is_none() && function.data.is_some() {
            function.set(value)?;
        }
        Ok(function)
    }

    /// Get the function definition.
    pub fn def(&self) -> &Arc<FunctionDef> {
        &self.def
    }

    /// Stream number.
    pub fn stream(&self) -> u8 {
        self.def.stream
    }

    /// Function number.
    pub fn function(&self) -> u8 {
        self.def.function
    }

    /// Function has a reply.
    pub fn has_reply(&self) -> bool {
        self.def.has_reply
    }

    /// Function requires a reply.
    pub fn is_reply_required(&self) -> bool {
        self.def.is_reply_required
    }

    /// Function can be sent to host.
    pub fn to_host(&self) -> bool {
        self.def.to_host
    }

    /// Function can be sent to equipment.
    pub fn to_equipment(&self) -> bool {
        self.def.to_equipment
    }

    /// Function can be multi block.
    pub fn is_multi_block(&self) -> bool {
        self.def.is_multi_block
    }

    /// Get the data variable (None for header only functions).
    pub fn data(&self) -> Option<&Variable> {
        self.data.as_ref()
    }

    /// Get the data variable mutably.
    pub fn data_mut(&mut self) -> Option<&mut Variable> {
        self.data.as_mut()
    }

    /// Set the value of the function data.
    pub fn set(&mut self, value: impl Into<Value>) -> Result<()> {
        match &mut self.data {
            Some(data) => data.set(value),
            None => Err(Error::typ(format!(
                "S{}F{} is header only and can't hold data",
                self.stream(),
                self.function()
            ))),
        }
    }

    /// Get the value of the function data ([`Value::None`] for header only functions).
    pub fn get(&self) -> Value {
        self.data.as_ref().map_or(Value::None, Variable::get)
    }

    /// Get a named field of the data.
    pub fn field(&self, name: &str) -> Option<&Variable> {
        self.data.as_ref().and_then(|d| d.field(name))
    }

    /// Get a named field of the data mutably.
    pub fn field_mut(&mut self, name: &str) -> Option<&mut Variable> {
        self.data.as_mut().and_then(|d| d.field_mut(name))
    }

    /// Set a named field of the data.
    pub fn set_field(&mut self, name: &str, value: impl Into<Value>) -> Result<()> {
        self.field_mut(name)
            .ok_or_else(|| Error::key(name.to_string()))?
            .set(value)
    }

    /// Get a child of the data by index.
    pub fn at(&self, index: usize) -> Option<&Variable> {
        self.data.as_ref().and_then(|d| d.at(index))
    }

    /// Iterate over the children of the data.
    pub fn children(&self) -> std::slice::Iter<'_, Variable> {
        match &self.data {
            Some(data) => data.children(),
            None => [].iter(),
        }
    }

    /// Number of items in the data.
    pub fn len(&self) -> usize {
        self.data.as_ref().map_or(0, Variable::len)
    }

    /// Check if the data has no items.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Append an item to the data, if the data is an array.
    pub fn append(&mut self, value: impl Into<Value>) -> Result<()> {
        match &mut self.data {
            Some(data) => data.append(value),
            None => Err(Error::typ("function has no attribute 'append'")),
        }
    }

    /// Encode the data.
    pub fn encode(&self) -> Result<Vec<u8>> {
        match &self.data {
            Some(data) => data.encode(),
            None => Ok(Vec::new()),
        }
    }

    /// Decode data into the function.
    pub fn decode(&mut self, data: &[u8]) -> Result<()> {
        if let Some(var) = &mut self.data {
            var.decode(data, 0)?;
        }
        Ok(())
    }

    /// Get the textual representation of the structure.
    pub fn get_format(&self) -> String {
        self.def.get_format()
    }
}

impl fmt::Display for StreamFunction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let wait = if self.is_reply_required() { " W" } else { "" };
        match &self.data {
            None => write!(f, "S{}F{}{wait} .", self.stream(), self.function()),
            Some(data) => write!(
                f,
                "S{}F{}{wait}\n{} .",
                self.stream(),
                self.function(),
                indent_block(&data.to_string(), 2)
            ),
        }
    }
}

mod generated {
    #![allow(missing_docs, clippy::all)]
    use super::{FunctionDef, RawFunctionDef, StreamFunction};
    use crate::secs::Value;
    use crate::Result;
    use std::sync::{Arc, LazyLock};

    include!(concat!(env!("OUT_DIR"), "/functions_gen.rs"));
}

pub use generated::*;

/// Container for function definitions, used for decoding messages.
#[derive(Debug)]
pub struct StreamsFunctions {
    functions: RwLock<Vec<Arc<FunctionDef>>>,
    data_items: DataItems,
}

impl Default for StreamsFunctions {
    fn default() -> Self {
        Self::new()
    }
}

impl Clone for StreamsFunctions {
    fn clone(&self) -> Self {
        Self {
            functions: RwLock::new(self.functions.read().expect("lock").clone()),
            data_items: self.data_items.clone(),
        }
    }
}

impl StreamsFunctions {
    /// Create a container with all predefined functions.
    pub fn new() -> Self {
        static ALL: LazyLock<Vec<Arc<FunctionDef>>> = LazyLock::new(all);
        Self {
            functions: RwLock::new(ALL.clone()),
            data_items: DataItems::new(),
        }
    }

    /// Create a container with a list of functions and data items.
    pub fn with_functions(functions: Vec<Arc<FunctionDef>>, data_items: DataItems) -> Self {
        Self {
            functions: RwLock::new(functions),
            data_items,
        }
    }

    /// Get all functions of a stream.
    pub fn stream(&self, stream: u8) -> Vec<Arc<FunctionDef>> {
        self.functions
            .read()
            .expect("lock")
            .iter()
            .filter(|f| f.stream == stream)
            .cloned()
            .collect()
    }

    /// Get a specific function.
    pub fn function(&self, stream: u8, function: u8) -> Option<Arc<FunctionDef>> {
        self.functions
            .read()
            .expect("lock")
            .iter()
            .find(|f| f.stream == stream && f.function == function)
            .cloned()
    }

    /// Decode the data of a message to a function object.
    pub fn decode(&self, stream: u8, function: u8, data: &[u8]) -> Result<StreamFunction> {
        let def = self.function(stream, function).ok_or_else(|| {
            Error::value(format!(
                "Decoding failed, invalid message S{stream}F{function}"
            ))
        })?;

        let mut result = StreamFunction::new(def);
        result.decode(data)?;
        Ok(result)
    }

    /// Decode a message to a function object.
    pub fn decode_message(
        &self,
        message: Option<&crate::common::Message>,
    ) -> Result<StreamFunction> {
        let message = message.ok_or_else(|| Error::value("Decoding failed, missing message"))?;
        self.decode(
            message.header.stream(),
            message.header.function(),
            &message.data,
        )
    }

    /// Add or replace a function definition.
    pub fn update(&self, function: FunctionDef) {
        let mut functions = self.functions.write().expect("lock");
        functions.retain(|f| !(f.stream == function.stream && f.function == function.function));
        functions.push(Arc::new(function));
    }

    /// Get the data items container.
    pub fn data_items(&self) -> &DataItems {
        &self.data_items
    }
}
