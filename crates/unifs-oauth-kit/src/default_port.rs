//! The default tokio adapter of the loopback port (specs/unifs-oauth-kit.md
//! §4.6, §6.4, §5.4).
//!
//! The adapter is the only place where sockets, time-based waiting and
//! cancellation polling happen. No tokio type appears in any public
//! signature; the adapter captures the current runtime handle at
//! construction, so it must be built inside a tokio context (unifs-app owns
//! the runtime; technical-spec.md §4.6). The cancellation check is observed
//! at the cancel-poll interval, so a set check is seen within one interval.

use std::num::NonZeroU16;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Handle;
use tokio::time::Instant;

use crate::error::Error;
use crate::port::{Accepted, LoopbackPort, ReadOutcome, ResponseWritten};
use crate::session::validate_cancel_poll_interval;

/// Read limit of the whole request (§5.4).
const REQUEST_MAX: usize = 8192;

/// The default loopback port on the current tokio runtime.
///
/// # Errors
///
/// A cancel-poll interval outside the §8 bounds.
pub fn default_loopback_port(cancel_poll_ms: u64) -> Result<TokioLoopbackPort, Error> {
    let cancel_poll =
        Duration::from_millis(validate_cancel_poll_interval(cancel_poll_ms).map_err(Error::from)?);
    Ok(TokioLoopbackPort {
        handle: Handle::current(),
        cancel_poll,
        anchor_instant: Instant::now(),
        anchor_unix_ms: unix_now_ms(),
        listener: None,
        connection: None,
    })
}

/// Wall-clock milliseconds since the Unix epoch, for anchoring the deadline
/// timestamps of the injected clock onto the adapter's monotonic timer.
/// Anchored once at construction; skew inside one wait is bounded by the
/// wait length, and the integration deadlines are generous (§11 item 15).
fn unix_now_ms() -> i64 {
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(delta) => i64::try_from(delta.as_millis()).unwrap_or(0),
        Err(_) => 0,
    }
}

/// The default loopback port (§4.6): one listener plus one current
/// connection, driven on the captured tokio runtime.
pub struct TokioLoopbackPort {
    handle: Handle,
    cancel_poll: Duration,
    anchor_instant: Instant,
    anchor_unix_ms: i64,
    listener: Option<TcpListener>,
    connection: Option<TcpStream>,
}

impl TokioLoopbackPort {
    /// The monotonic instant of an injected-clock deadline (§4.6).
    fn deadline_instant(&self, deadline: unifs_types::Timestamp) -> Instant {
        let delta = deadline.unix_ms.saturating_sub(self.anchor_unix_ms);
        let ms = u64::try_from(delta.max(0)).unwrap_or(0);
        self.anchor_instant + Duration::from_millis(ms)
    }
}

impl LoopbackPort for TokioLoopbackPort {
    fn bind_loopback(&mut self) -> Result<NonZeroU16, Error> {
        let handle = self.handle.clone();
        let bound = handle.block_on(async { TcpListener::bind("127.0.0.1:0").await });
        let listener = bound.map_err(|_| Error::listener_bind_failed())?;
        let port = listener.local_addr().map_err(|_| Error::listener_bind_failed())?.port();
        self.listener = Some(listener);
        NonZeroU16::new(port).ok_or_else(Error::listener_bind_failed)
    }

    fn accept_until(
        &mut self,
        deadline: unifs_types::Timestamp,
        cancel: &mut dyn FnMut() -> bool,
    ) -> Accepted {
        let handle = self.handle.clone();
        let deadline_instant = self.deadline_instant(deadline);
        let cancel_poll = self.cancel_poll;
        let Some(listener) = self.listener.as_ref() else {
            return Accepted::IoFailed;
        };
        // The async block captures only locals; the accepted stream comes
        // back and is stored afterwards.
        let wait = handle.block_on(async move {
            let mut poll = {
                let mut poll = tokio::time::interval(cancel_poll);
                poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                poll
            };
            poll.tick().await; // the first tick fires immediately
            loop {
                tokio::select! {
                    result = listener.accept() => {
                        return match result {
                            Ok((stream, _addr)) => Ok(stream),
                            Err(_) => Err(Accepted::IoFailed),
                        };
                    }
                    _ = poll.tick() => {
                        if cancel() {
                            return Err(Accepted::Cancelled);
                        }
                        if Instant::now() >= deadline_instant {
                            return Err(Accepted::Deadline);
                        }
                    }
                }
            }
        });
        match wait {
            Ok(stream) => {
                self.connection = Some(stream);
                Accepted::Connection
            }
            Err(accepted) => accepted,
        }
    }

    fn read_request(
        &mut self,
        deadline: unifs_types::Timestamp,
        cancel: &mut dyn FnMut() -> bool,
    ) -> ReadOutcome {
        let handle = self.handle.clone();
        let deadline_instant = self.deadline_instant(deadline);
        let cancel_poll = self.cancel_poll;
        let Some(stream) = self.connection.as_mut() else {
            return ReadOutcome::Dropped;
        };
        handle.block_on(async move {
            let mut poll = {
                let mut poll = tokio::time::interval(cancel_poll);
                poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                poll
            };
            poll.tick().await;
            let mut buffer: Vec<u8> = Vec::with_capacity(1024);
            let mut chunk = [0_u8; 1024];
            loop {
                if blank_line_at(&buffer).is_some() || buffer.len() >= REQUEST_MAX {
                    // Truncate to the read limit; the classifier answers
                    // rule 1 when the blank line never arrived (§5.4).
                    buffer.truncate(REQUEST_MAX);
                    return ReadOutcome::Complete(buffer);
                }
                tokio::select! {
                    result = stream.read(&mut chunk) => {
                        match result {
                            Ok(0) => {
                                // EOF: a connection that reached EOF is
                                // dropped (§4.6), but partial bytes still
                                // classify.
                                return if buffer.is_empty() {
                                    ReadOutcome::Dropped
                                } else {
                                    ReadOutcome::Complete(buffer)
                                };
                            }
                            Ok(n) => {
                                let room = REQUEST_MAX - buffer.len();
                                let take = n.min(room);
                                buffer.extend_from_slice(chunk.get(..take).unwrap_or(&[]));
                            }
                            Err(_) => return ReadOutcome::Dropped,
                        }
                    }
                    _ = poll.tick() => {
                        if cancel() || Instant::now() >= deadline_instant {
                            return ReadOutcome::Dropped;
                        }
                    }
                }
            }
        })
    }

    fn write_response(&mut self, bytes: &[u8]) -> ResponseWritten {
        let handle = self.handle.clone();
        let Some(stream) = self.connection.as_mut() else {
            return ResponseWritten::Failed;
        };
        let bytes = bytes.to_vec();
        handle.block_on(async move {
            match stream.write_all(&bytes).await {
                Ok(()) => match stream.flush().await {
                    Ok(()) => ResponseWritten::Sent,
                    Err(_) => ResponseWritten::Failed,
                },
                Err(_) => ResponseWritten::Failed,
            }
        })
    }

    fn close_connection(&mut self) {
        self.connection = None;
    }

    fn close_listener(&mut self) {
        self.listener = None;
    }
}

/// The byte position of the first `\r\n\r\n`, if present.
fn blank_line_at(bytes: &[u8]) -> Option<usize> {
    bytes.windows(4).position(|window| window == b"\r\n\r\n")
}
