//! Error type used throughout the crate.

use std::fmt;

/// Result alias using the crate [`Error`].
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Errors produced by the library.
#[derive(Debug)]
pub enum Error {
    /// A value is invalid for the requested operation (out of range, wrong length, ...).
    Value(String),
    /// A value has an unsupported type.
    Type(String),
    /// An index is out of range.
    Index(String),
    /// A key/name was not found.
    Key(String),
    /// Parsing of SML/SFDL text failed.
    Parse(String),
    /// A state machine transition is unknown.
    UnknownTransition(String),
    /// A state machine transition is not allowed from the current state.
    WrongSourceState {
        /// name of the transition
        transition: String,
        /// allowed source states
        expected: String,
        /// actual source state
        actual: String,
    },
    /// A connection related error.
    Connection(String),
    /// Underlying I/O error.
    Io(std::io::Error),
}

impl Error {
    pub(crate) fn value(msg: impl Into<String>) -> Self {
        Error::Value(msg.into())
    }

    pub(crate) fn typ(msg: impl Into<String>) -> Self {
        Error::Type(msg.into())
    }

    pub(crate) fn index(msg: impl Into<String>) -> Self {
        Error::Index(msg.into())
    }

    pub(crate) fn key(msg: impl Into<String>) -> Self {
        Error::Key(msg.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Value(msg) => write!(f, "value error: {msg}"),
            Error::Type(msg) => write!(f, "type error: {msg}"),
            Error::Index(msg) => write!(f, "index error: {msg}"),
            Error::Key(msg) => write!(f, "key error: {msg}"),
            Error::Parse(msg) => write!(f, "parse error: {msg}"),
            Error::UnknownTransition(name) => write!(f, "Invalid transition: {name}"),
            Error::WrongSourceState {
                transition,
                expected,
                actual,
            } => write!(
                f,
                "Invalid source state for transition '{transition}': {actual} (expected {expected})"
            ),
            Error::Connection(msg) => write!(f, "connection error: {msg}"),
            Error::Io(err) => write!(f, "io error: {err}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(err: std::io::Error) -> Self {
        Error::Io(err)
    }
}
