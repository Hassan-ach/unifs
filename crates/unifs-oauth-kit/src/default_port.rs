//! The default tokio adapter of the loopback port (specs/unifs-oauth-kit.md
//! §4.6, §6.4, §5.4).
//!
//! The adapter is the only place where sockets, time-based waiting and
//! cancellation polling happen. No tokio type appears in any public
//! signature; the adapter captures the current runtime handle at
//! construction. It requires a multi-thread runtime (unifs-app owns one;
//! technical-spec.md §4.6) and is driven from synchronous code: either a
//! blocking thread or async code on that runtime, where `block_in_place`
//! keeps the worker available. The cancellation check is observed at the
//! cancel-poll interval, so a set check is seen within one interval.
//!
//! The wall-clock anchor for the injected-clock deadline comes from the
//! injected `Clock`; the adapter never reads the operating-system wall
//! clock (§1.2).

use std::future::Future;
use std::num::NonZeroU16;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::{Handle, RuntimeFlavor};
use tokio::time::Instant;
use unifs_support::Clock;

use crate::error::Error;
use crate::limits::REQUEST_MAX;
use crate::port::{Accepted, LoopbackPort, ReadOutcome, ResponseWritten};
use crate::secret::SecretValue;
use crate::session::validate_cancel_poll_interval;

/// The default loopback port on the current tokio runtime.
///
/// The §4.6 trait is synchronous, so the adapter drives the runtime with
/// `Handle::block_on`. Construct it inside the target runtime's context
/// (`Runtime::enter` or `block_on`) with the IO and time drivers enabled,
/// then call its methods from a blocking thread, or from async code on a
/// multi-thread runtime: the adapter then uses `block_in_place`, so the
/// worker thread is replaced while it waits. A `current_thread` runtime is
/// rejected at construction because it cannot drive IO or timers while the
/// only runtime thread is blocked. Pass the same clock the caller gives to
/// `await_callback`, so the deadline anchor and the wait agree.
///
/// # Errors
///
/// A cancel-poll interval outside the §8 bounds, no current tokio runtime or
/// a `current_thread` runtime (`oauth.listener.runtime_unavailable`), or a
/// failing injected clock.
pub fn default_loopback_port(
    cancel_poll_ms: u64,
    clock: &dyn Clock,
) -> Result<TokioLoopbackPort, Error> {
    let cancel_poll =
        Duration::from_millis(validate_cancel_poll_interval(cancel_poll_ms).map_err(Error::from)?);
    let handle = Handle::try_current().map_err(|_| Error::listener_runtime_unavailable())?;
    if handle.runtime_flavor() != RuntimeFlavor::MultiThread {
        return Err(Error::listener_runtime_unavailable());
    }
    let anchor_unix_ms = clock.now().map_err(Error::from)?.unix_ms;
    Ok(TokioLoopbackPort {
        handle,
        cancel_poll,
        anchor_instant: Instant::now(),
        anchor_unix_ms,
        listener: None,
        connection: None,
    })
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
    ///
    /// A deadline beyond the representable timer range waits a bounded long
    /// time instead of panicking. No legitimate deadline reaches the clamp:
    /// the consent timeout is at most one hour (§8), and `await_callback`
    /// validates the timestamp before the port sees it.
    fn deadline_instant(&self, deadline: unifs_types::Timestamp) -> Instant {
        let delta = deadline.unix_ms.saturating_sub(self.anchor_unix_ms);
        let ms = u64::try_from(delta.max(0)).unwrap_or(0);
        self.anchor_instant
            .checked_add(Duration::from_millis(ms))
            .unwrap_or(self.anchor_instant + Duration::from_secs(365 * 24 * 60 * 60))
    }
}

/// Drives a future on the captured runtime from synchronous code.
///
/// Returns `None` when the adapter is called from async code on a
/// `current_thread` runtime, where blocking would stop the only driver.
/// Callers map `None` to their operation's failure outcome.
fn drive<F: Future>(handle: &Handle, future: F) -> Option<F::Output> {
    match Handle::try_current() {
        Ok(current) if current.runtime_flavor() == RuntimeFlavor::MultiThread => {
            Some(tokio::task::block_in_place(|| handle.block_on(future)))
        }
        Ok(_) => None,
        Err(_) => Some(handle.block_on(future)),
    }
}

impl LoopbackPort for TokioLoopbackPort {
    fn bind_loopback(&mut self) -> Result<NonZeroU16, Error> {
        let handle = self.handle.clone();
        let Some(bound) = drive(&handle, async { TcpListener::bind("127.0.0.1:0").await }) else {
            return Err(Error::listener_bind_failed());
        };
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
        let wait = {
            let Some(listener) = self.listener.as_ref() else {
                return Accepted::IoFailed;
            };
            // The async block captures only locals; the accepted stream comes
            // back and is stored afterwards.
            drive(&handle, async move {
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
            })
        };
        let Some(wait) = wait else {
            return Accepted::IoFailed;
        };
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
        let outcome = drive(&handle, async move {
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
                    return ReadOutcome::Complete(SecretValue::from_bytes(buffer));
                }
                tokio::select! {
                    result = stream.read(&mut chunk) => {
                        match result {
                            // EOF drops the connection (§4.6); partial bytes
                            // are not a complete request.
                            Ok(0) => return ReadOutcome::Dropped,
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
        });
        outcome.unwrap_or(ReadOutcome::Dropped)
    }

    fn write_response(&mut self, bytes: &[u8]) -> ResponseWritten {
        let handle = self.handle.clone();
        let Some(stream) = self.connection.as_mut() else {
            return ResponseWritten::Failed;
        };
        let bytes = bytes.to_vec();
        let outcome = drive(&handle, async move {
            match stream.write_all(&bytes).await {
                Ok(()) => match stream.flush().await {
                    Ok(()) => ResponseWritten::Sent,
                    Err(_) => ResponseWritten::Failed,
                },
                Err(_) => ResponseWritten::Failed,
            }
        });
        outcome.unwrap_or(ResponseWritten::Failed)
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
