//! The injected loopback port (specs/unifs-oauth-kit.md §4.6).
//!
//! The port is the only place where sockets, time-based waiting and
//! cancellation polling happen (§1.2). The kit defines the port as a trait;
//! the default implementation is the tokio adapter of this crate and a test
//! implementation is a scripted fake. No runtime type appears here.

use std::num::NonZeroU16;

use unifs_types::Timestamp;

use crate::error::Error;
use crate::secret::SecretValue;

/// How `accept_until` ended (§4.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accepted {
    /// One connection was accepted and is now the current connection.
    Connection,
    /// The deadline was reached before a connection arrived.
    Deadline,
    /// Cancellation was observed while waiting.
    Cancelled,
    /// Accept failed on the listener.
    IoFailed,
}

/// How `read_request` ended (§4.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadOutcome {
    /// The request bytes are complete, up to the blank line or the read
    /// limit of §5.4. The bytes carry the request target, so they are a
    /// secret value: redacted in `Debug` and wiped on drop (§9).
    Complete(SecretValue),
    /// The connection was dropped: EOF, read failure, deadline or
    /// cancellation during read.
    Dropped,
}

/// How `write_response` ended (§4.6): a failure is an outcome, not an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseWritten {
    Sent,
    Failed,
}

/// One listening socket with its current connection, owned by one caller
/// until the wait ends (§3, §6.5). The current listener and connection are
/// implicit state of the port between calls.
pub trait LoopbackPort {
    /// Binds a listening socket to 127.0.0.1 with an OS-assigned port 1 to
    /// 65535 (§4.6).
    fn bind_loopback(&mut self) -> Result<NonZeroU16, Error>;

    /// Waits for one connection until the deadline, observing the
    /// cancellation check at the cancel-poll interval (§4.6, §6.4).
    fn accept_until(&mut self, deadline: Timestamp, cancel: &mut dyn FnMut() -> bool) -> Accepted;

    /// Reads the request bytes of the current connection, bounded by §5.4.
    /// Never returns more than the read limit; a connection that reaches the
    /// deadline, reaches EOF or fails is dropped (§4.6).
    fn read_request(
        &mut self,
        deadline: Timestamp,
        cancel: &mut dyn FnMut() -> bool,
    ) -> ReadOutcome;

    /// Sends the whole response of §5.7, or reports a write failure (§4.6).
    fn write_response(&mut self, bytes: &[u8]) -> ResponseWritten;

    /// Closes the current connection. Idempotent (§4.6).
    fn close_connection(&mut self);

    /// Closes the listening socket. Idempotent (§4.6).
    fn close_listener(&mut self);
}
