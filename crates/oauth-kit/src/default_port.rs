use std::future::Future;
use std::num::NonZeroU16;
use std::time::Duration;

use support::Clock;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::{Handle, RuntimeFlavor};
use tokio::time::Instant;

use crate::error::Error;
use crate::limits::REQUEST_MAX;
use crate::port::{Accepted, LoopbackPort, ReadOutcome, ResponseWritten};
use crate::secret::SecretValue;
use crate::session::validate_cancel_poll_interval;

const FIRST_BYTE_GRACE: Duration = Duration::from_secs(2);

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

pub struct TokioLoopbackPort {
    handle: Handle,
    cancel_poll: Duration,
    anchor_instant: Instant,
    anchor_unix_ms: i64,
    listener: Option<TcpListener>,
    connection: Option<TcpStream>,
}

impl TokioLoopbackPort {
    fn deadline_instant(&self, deadline: types::Timestamp) -> Instant {
        let delta = deadline.unix_ms.saturating_sub(self.anchor_unix_ms);
        let ms = u64::try_from(delta.max(0)).unwrap_or(0);
        self.anchor_instant
            .checked_add(Duration::from_millis(ms))
            .unwrap_or(self.anchor_instant + Duration::from_secs(365 * 24 * 60 * 60))
    }
}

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
        deadline: types::Timestamp,
        cancel: &mut dyn FnMut() -> bool,
    ) -> Accepted {
        let handle = self.handle.clone();
        let deadline_instant = self.deadline_instant(deadline);
        let cancel_poll = self.cancel_poll;
        let wait = {
            let Some(listener) = self.listener.as_ref() else {
                return Accepted::IoFailed;
            };

            drive(&handle, async move {
                let mut poll = {
                    let mut poll = tokio::time::interval(cancel_poll);
                    poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                    poll
                };
                poll.tick().await;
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
        deadline: types::Timestamp,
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
            let first_byte_deadline = Instant::now() + FIRST_BYTE_GRACE;
            let mut first_byte_received = false;
            let mut buffer: Vec<u8> = Vec::with_capacity(1024);
            let mut chunk = [0_u8; 1024];
            loop {
                if blank_line_at(&buffer).is_some() || buffer.len() >= REQUEST_MAX {
                    buffer.truncate(REQUEST_MAX);
                    return ReadOutcome::Complete(SecretValue::from_bytes(buffer));
                }
                tokio::select! {
                    result = stream.read(&mut chunk) => {
                        match result {

                            Ok(0) => return ReadOutcome::Dropped,
                            Ok(n) => {
                                first_byte_received = true;
                                let room = REQUEST_MAX - buffer.len();
                                let take = n.min(room);
                                buffer.extend_from_slice(chunk.get(..take).unwrap_or(&[]));
                            }
                            Err(_) => return ReadOutcome::Dropped,
                        }
                    }
                    _ = tokio::time::sleep_until(first_byte_deadline), if !first_byte_received => {
                        return ReadOutcome::Dropped;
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

fn blank_line_at(bytes: &[u8]) -> Option<usize> {
    bytes.windows(4).position(|window| window == b"\r\n\r\n")
}
