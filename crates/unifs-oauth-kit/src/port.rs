use std::num::NonZeroU16;

use unifs_types::Timestamp;

use crate::error::Error;
use crate::secret::SecretValue;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accepted {
    Connection,

    Deadline,

    Cancelled,

    IoFailed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadOutcome {
    Complete(SecretValue),

    Dropped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseWritten {
    Sent,
    Failed,
}

pub trait LoopbackPort {
    fn bind_loopback(&mut self) -> Result<NonZeroU16, Error>;

    fn accept_until(&mut self, deadline: Timestamp, cancel: &mut dyn FnMut() -> bool) -> Accepted;

    fn read_request(
        &mut self,
        deadline: Timestamp,
        cancel: &mut dyn FnMut() -> bool,
    ) -> ReadOutcome;

    fn write_response(&mut self, bytes: &[u8]) -> ResponseWritten;

    fn close_connection(&mut self);

    fn close_listener(&mut self);
}
