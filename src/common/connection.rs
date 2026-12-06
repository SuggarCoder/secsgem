//! Connection abstraction.

use std::fmt;

use super::Callbacks;

/// Events of a connection.
#[derive(Default)]
pub struct ConnectionEvents {
    /// Called when a connection was established.
    pub connected: Callbacks<()>,
    /// Called when data was received.
    pub data: Callbacks<[u8]>,
    /// Called before the connection is separated.
    pub disconnecting: Callbacks<()>,
    /// Called after the connection was separated.
    pub disconnected: Callbacks<()>,
}

impl fmt::Debug for ConnectionEvents {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectionEvents").finish_non_exhaustive()
    }
}

/// Byte stream connection to a remote device.
pub trait Connection: Send + Sync {
    /// Enable the connection (open port / start connecting).
    fn enable(&self);

    /// Disable the connection (close port and stop threads).
    fn disable(&self);

    /// Send data to the remote. Returns true if successful.
    fn send_data(&self, data: &[u8]) -> bool;

    /// Check if a connection is established.
    fn connected(&self) -> bool;

    /// Check if the connection is about to be separated.
    fn disconnecting(&self) -> bool;

    /// Events of the connection.
    fn events(&self) -> &ConnectionEvents;
}
