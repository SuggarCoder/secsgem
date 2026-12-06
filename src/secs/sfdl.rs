//! SECS function definition language (SFDL) tokenizer and parser.
//!
//! SFDL describes the structure of a stream/function, for example:
//!
//! ```text
//! < L
//!   < DATAID >
//!   < L RPT
//!     < L
//!       < RPTID >
//!       < L
//!         < VID >
//!       >
//!     >
//!   >
//! >
//! ```
//!
//! A list with exactly one child describes an array of that child, lists can be named with a token after
//! the `L`.

use std::fmt;

use crate::secs::data_items::DataItems;
use crate::secs::variables::DataFormat;

/// Error while parsing SFDL text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SfdlParseError {
    message: String,
    /// Location of the error.
    pub location: SfdlSourceLocation,
}

impl fmt::Display for SfdlParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for SfdlParseError {}

impl From<SfdlParseError> for crate::Error {
    fn from(err: SfdlParseError) -> Self {
        crate::Error::Parse(err.message)
    }
}

/// Location of a token in the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SfdlSourceLocation {
    /// line (1 based, -1 if uninitialized)
    pub line: i64,
    /// column (1 based, -1 if uninitialized)
    pub column: i64,
}

impl SfdlSourceLocation {
    fn new(line: i64, column: i64) -> Self {
        Self { line, column }
    }

    fn uninitialized() -> Self {
        Self::new(-1, -1)
    }

    fn reset(&mut self) {
        self.line = -1;
        self.column = -1;
    }

    fn update_uninitialized(&mut self, line: i64, column: i64) {
        if self.line == -1 {
            self.line = line;
        }
        if self.column == -1 {
            self.column = column;
        }
    }
}

/// Type of a SFDL token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SfdlTokenType {
    /// `<`
    OpenTag,
    /// `>`
    CloseTag,
    /// name of a data item
    DataItem,
    /// `L`
    List,
    /// name of a list
    ListName,
}

/// SFDL token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SfdlToken {
    /// token type
    pub typ: SfdlTokenType,
    /// token text
    pub value: String,
    /// token location
    pub location: SfdlSourceLocation,
}

impl fmt::Display for SfdlToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{:05}|{:05}] {}",
            self.location.line, self.location.column, self.value
        )
    }
}

/// Container for SFDL tokens with a read pointer.
#[derive(Clone, Debug, Default)]
pub struct SfdlTokens {
    tokens: Vec<SfdlToken>,
    pointer: isize,
}

impl SfdlTokens {
    fn new(tokens: Vec<SfdlToken>) -> Self {
        Self {
            tokens,
            pointer: -1,
        }
    }

    /// Get the next token.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Option<&SfdlToken> {
        self.pointer += 1;
        self.tokens.get(self.pointer as usize)
    }

    /// Check if another token is available.
    pub fn available(&self) -> bool {
        (self.tokens.len() as isize) > self.pointer + 1
    }

    /// Look at a token ahead of the current position (1 = next token).
    pub fn peek(&self, ahead: isize) -> Option<&SfdlToken> {
        let index = self.pointer + ahead;
        if index < 0 {
            return None;
        }
        self.tokens.get(index as usize)
    }

    /// Get all tokens.
    pub fn all(&self) -> &[SfdlToken] {
        &self.tokens
    }

    /// Names of the data items used in the tokens.
    pub fn data_items(&self) -> Vec<&str> {
        self.tokens
            .iter()
            .filter(|t| t.typ == SfdlTokenType::DataItem)
            .map(|t| t.value.as_str())
            .collect()
    }
}

/// Tokenizer for SFDL source text.
#[derive(Clone, Debug)]
pub struct SfdlTokenizer {
    source_lines: Vec<String>,
    tokens: SfdlTokens,
}

const WHITESPACES: &str = " \t\n\r";
const OPERATORS: &str = "<>";
const COMMENT_START: &str = "#";
const COMMENT_END: &str = "\n\r";

struct Reader<'a> {
    chars: std::str::Chars<'a>,
    line: i64,
    col: i64,
    source_lines: Vec<String>,
}

impl Reader<'_> {
    fn get_char(&mut self) -> Option<char> {
        let ch = self.chars.next();
        self.col += 1;

        match ch {
            Some('\n') => {
                self.source_lines.push(String::new());
                self.line += 1;
                self.col = 0;
            }
            Some('\r') => self.col = 0,
            Some(c) => self.source_lines.last_mut().expect("line").push(c),
            None => {}
        }

        ch
    }
}

impl SfdlTokenizer {
    /// Tokenize a source text, validating its structure against the data items.
    pub fn new(source: &str, data_items: &DataItems) -> Result<Self, SfdlParseError> {
        let mut reader = Reader {
            chars: source.chars(),
            line: 1,
            col: 1,
            source_lines: vec![String::new()],
        };

        let mut current_token = String::new();
        let mut in_comment = false;
        let mut location = SfdlSourceLocation::uninitialized();
        let mut elements: Vec<(String, SfdlSourceLocation)> = Vec::new();

        loop {
            location.update_uninitialized(reader.line, reader.col);

            let Some(ch) = reader.get_char() else {
                if !current_token.is_empty() {
                    elements.push((current_token.clone(), location));
                }
                break;
            };

            if COMMENT_START.contains(ch) {
                in_comment = true;
            }

            if in_comment {
                if COMMENT_END.contains(ch) {
                    in_comment = false;
                }
                continue;
            }

            if WHITESPACES.contains(ch) {
                if !current_token.is_empty() {
                    elements.push((std::mem::take(&mut current_token), location));
                }
                location.reset();
                continue;
            }

            if OPERATORS.contains(ch) {
                let mut line = location.line;
                let mut column = location.column;

                if !current_token.is_empty() {
                    elements.push((std::mem::take(&mut current_token), location));
                    line = reader.line;
                    column = if reader.col > 1 {
                        reader.col - 1
                    } else {
                        reader.col
                    };
                }

                elements.push((ch.to_string(), SfdlSourceLocation::new(line, column.max(1))));
                location.reset();
                continue;
            }

            current_token.push(ch);
        }

        let mut tokenizer = Self {
            source_lines: reader.source_lines,
            tokens: SfdlTokens::default(),
        };

        let mut elements = std::collections::VecDeque::from(elements);
        let mut tokens = Vec::new();
        tokenizer.process_tokens(&mut elements, &mut tokens, data_items)?;
        tokenizer.tokens = SfdlTokens::new(tokens);

        Ok(tokenizer)
    }

    /// Get the tokens.
    pub fn tokens(&self) -> &SfdlTokens {
        &self.tokens
    }

    /// Get the tokens mutably.
    pub fn tokens_mut(&mut self) -> &mut SfdlTokens {
        &mut self.tokens
    }

    /// Get a line of the source (0 based).
    pub fn source_line(&self, line: usize) -> &str {
        self.source_lines.get(line).map_or("", String::as_str)
    }

    fn error(&self, message: &str, location: SfdlSourceLocation, offset: i64) -> SfdlParseError {
        let prefix = " ".repeat(usize::try_from(location.column + offset - 1).unwrap_or(0));
        let line = usize::try_from(location.line - 1).unwrap_or(0);
        SfdlParseError {
            message: format!("\n{}\n{prefix}^-- {message}", self.source_line(line)),
            location,
        }
    }

    fn token_error(&self, message: &str, token: &SfdlToken, end: bool) -> SfdlParseError {
        let offset = if end {
            token.value.chars().count() as i64
        } else {
            0
        };
        self.error(message, token.location, offset)
    }

    fn process_tokens(
        &self,
        elements: &mut std::collections::VecDeque<(String, SfdlSourceLocation)>,
        tokens: &mut Vec<SfdlToken>,
        data_items: &DataItems,
    ) -> Result<(), SfdlParseError> {
        // opening token
        let Some((value, location)) = elements.pop_front() else {
            let message = "Opening tag '<' expected";
            return Err(match tokens.last() {
                Some(token) => self.token_error(message, token, true),
                None => self.error(message, SfdlSourceLocation::new(1, 1), 0),
            });
        };

        if value != "<" {
            return Err(self.error("Opening tag '<' expected", location, 0));
        }
        tokens.push(SfdlToken {
            typ: SfdlTokenType::OpenTag,
            value,
            location,
        });

        // item token
        let Some((item_name, item_location)) = elements.pop_front() else {
            return Err(self.token_error("Item expected", tokens.last().expect("token"), true));
        };

        if item_name == "L" {
            tokens.push(SfdlToken {
                typ: SfdlTokenType::List,
                value: item_name,
                location: item_location,
            });
            self.process_list_item_token(elements, tokens, data_items)?;
        } else {
            if data_items.item(&item_name).is_none() {
                return Err(self.error(
                    &format!("Unknown data type {item_name}"),
                    item_location,
                    0,
                ));
            }
            tokens.push(SfdlToken {
                typ: SfdlTokenType::DataItem,
                value: item_name,
                location: item_location,
            });
        }

        // closing token
        let Some((value, location)) = elements.pop_front() else {
            return Err(self.token_error(
                "Closing tag '>' expected",
                tokens.last().expect("token"),
                true,
            ));
        };

        if value != ">" {
            return Err(self.error("Closing tag '>' expected", location, 0));
        }
        tokens.push(SfdlToken {
            typ: SfdlTokenType::CloseTag,
            value,
            location,
        });

        Ok(())
    }

    fn process_list_item_token(
        &self,
        elements: &mut std::collections::VecDeque<(String, SfdlSourceLocation)>,
        tokens: &mut Vec<SfdlToken>,
        data_items: &DataItems,
    ) -> Result<(), SfdlParseError> {
        let message = "Expected opening '<' or closing '>' tag";

        let Some((next, _)) = elements.front() else {
            return Err(self.token_error(message, tokens.last().expect("token"), true));
        };

        if !OPERATORS.contains(next.as_str()) {
            let (value, location) = elements.pop_front().expect("checked");
            tokens.push(SfdlToken {
                typ: SfdlTokenType::ListName,
                value,
                location,
            });
        }

        loop {
            match elements.front() {
                Some((next, _)) if OPERATORS.contains(next.as_str()) => {
                    if next == ">" {
                        return Ok(());
                    }
                    self.process_tokens(elements, tokens, data_items)?;
                }
                _ => return Err(self.token_error(message, tokens.last().expect("token"), true)),
            }
        }
    }

    /// Parse the tokens into a data format.
    pub fn parse(mut self, data_items: &DataItems) -> Result<DataFormat, SfdlParseError> {
        let raw = self.generate(data_items, None)?;
        Ok(raw.into_format())
    }

    fn generate(
        &mut self,
        data_items: &DataItems,
        mut token_name: Option<String>,
    ) -> Result<Raw, SfdlParseError> {
        let opening = self.tokens.next().cloned().ok_or_else(|| {
            self.error("Opening tag '<' expected", SfdlSourceLocation::new(1, 1), 0)
        })?;
        if opening.value != "<" {
            return Err(self.token_error("Opening tag '<' expected", &opening, false));
        }

        let item_token = self
            .tokens
            .next()
            .cloned()
            .ok_or_else(|| self.token_error("Item expected", &opening, true))?;
        let item_name = item_token.value.to_uppercase();

        if item_name != "L" {
            let spec = data_items.item(&item_name).ok_or_else(|| {
                self.token_error(
                    &format!("Unknown data type {item_name}"),
                    &item_token,
                    false,
                )
            })?;

            if !self.tokens.available() {
                return Err(self.token_error("Closing tag '>' expected", &item_token, true));
            }
            let closing = self.tokens.next().cloned().expect("available");
            if closing.value != ">" {
                return Err(self.token_error("Closing tag '>' expected", &closing, false));
            }

            return Ok(Raw::Item(spec));
        }

        let mut item_key_token = None;
        if let Some(next) = self.tokens.peek(1) {
            if !OPERATORS.contains(next.value.as_str()) {
                let key = self.tokens.next().cloned().expect("peeked");
                token_name = Some(key.value.clone());
                item_key_token = Some(key);
            }
        }

        let mut sub_items = Vec::new();

        let ahead_is_list = self.tokens.peek(2).is_some_and(|t| t.value == "L");
        if !ahead_is_list {
            if let Some(name) = token_name.take() {
                sub_items.push(Raw::Name(name));
            }
        }

        loop {
            let next = self.tokens.peek(1).map(|t| t.value.clone());
            match next.as_deref() {
                Some(">") => {
                    self.tokens.next();
                    return Ok(Raw::List(sub_items));
                }
                Some("<") => {
                    let name = item_key_token.as_ref().map(|t| t.value.clone());
                    sub_items.push(self.generate(data_items, name)?);
                }
                _ => {
                    let last = item_key_token.as_ref().unwrap_or(&item_token);
                    return Err(self.token_error(
                        "Expected opening '<' or closing '>' tag",
                        last,
                        true,
                    ));
                }
            }
        }
    }
}

/// Intermediate structure equal to the nested list representation of the Python implementation.
enum Raw {
    Name(String),
    Item(crate::secs::variables::ItemSpec),
    List(Vec<Raw>),
}

impl Raw {
    fn into_format(self) -> DataFormat {
        match self {
            Raw::Item(spec) => DataFormat::Item(spec),
            Raw::Name(name) => DataFormat::list(Some(&name), Vec::new()),
            Raw::List(mut items) => {
                if items.len() == 1 {
                    let item = items.pop().expect("one item");
                    return DataFormat::array(item.into_format());
                }

                let mut name = None;
                let mut formats = Vec::new();
                for item in items {
                    match item {
                        Raw::Name(n) => name = Some(n),
                        other => formats.push(other.into_format()),
                    }
                }
                DataFormat::List {
                    name,
                    items: formats,
                }
            }
        }
    }
}

/// Parse SFDL text into a data format.
pub fn parse(source: &str, data_items: &DataItems) -> Result<DataFormat, SfdlParseError> {
    SfdlTokenizer::new(source, data_items)?.parse(data_items)
}
