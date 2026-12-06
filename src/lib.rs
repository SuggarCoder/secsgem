//! # secsgem
//!
//! Rust SECS/GEM implementation.
//!
//! The crate is organised in layers:
//!
//! * [`common`] - shared infrastructure (connections, protocol base, events, state machines, ...)
//! * [`hsms`] - HSMS (SEMI E37) protocol over TCP/IP
//! * [`secsi`] - SECS-I (SEMI E4) protocol over RS-232
//! * [`secsitcp`] - SECS-I protocol tunneled over TCP/IP
//! * [`secs`] - SECS-II (SEMI E5) message layer: variables, data items, streams/functions
//! * [`gem`] - GEM (SEMI E30) host and equipment handlers
//!
//! ```no_run
//! use std::sync::Arc;
//! use secsgem::common::DeviceType;
//! use secsgem::hsms::{HsmsConnectMode, HsmsSettings};
//! use secsgem::gem::GemHostHandler;
//!
//! let settings = HsmsSettings::new()
//!     .with_address("127.0.0.1")
//!     .with_port(5000)
//!     .with_connect_mode(HsmsConnectMode::Passive)
//!     .with_device_type(DeviceType::Host);
//!
//! let host = GemHostHandler::new(Arc::new(settings));
//! host.enable();
//! ```

#![warn(missing_docs)]

mod error;

pub mod common;
pub mod gem;
pub mod hsms;
pub mod secs;
pub mod secsi;
pub mod secsitcp;

pub use error::{Error, Result};

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;
