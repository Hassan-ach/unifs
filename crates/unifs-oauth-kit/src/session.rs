use std::num::NonZeroU16;

use unifs_support::{validate_timestamp, Clock};
use unifs_types::Timestamp;

use crate::error::Error;
use crate::pages::Response;
use crate::port::{Accepted, LoopbackPort, ReadOutcome};
use crate::redirect::validate_redirect_path;
use crate::secret::SecretValue;
use crate::wait::{StepResult, WaitEvent, WaitMachine, WaitOutcome, WaitState};

pub const CONSENT_TIMEOUT_DEFAULT_MS: u64 = 300_000;
pub const CONSENT_TIMEOUT_MIN_MS: u64 = 1_000;
pub const CONSENT_TIMEOUT_MAX_MS: u64 = 3_600_000;

pub const CANCEL_POLL_INTERVAL_DEFAULT_MS: u64 = 250;
pub const CANCEL_POLL_INTERVAL_MIN_MS: u64 = 10;
pub const CANCEL_POLL_INTERVAL_MAX_MS: u64 = 5_000;

pub fn validate_cancel_poll_interval(ms: u64) -> Result<u64, unifs_support::Error> {
    if (CANCEL_POLL_INTERVAL_MIN_MS..=CANCEL_POLL_INTERVAL_MAX_MS).contains(&ms) {
        Ok(ms)
    } else {
        Err(unifs_support::Error::out_of_range(
            "oauth.cancel_poll_interval",
            CANCEL_POLL_INTERVAL_MIN_MS,
            CANCEL_POLL_INTERVAL_MAX_MS,
        ))
    }
}

pub struct LoopbackSession {
    port: Box<dyn LoopbackPort>,
    port_number: NonZeroU16,
    redirect_path: String,
    listener_open: bool,
}

impl LoopbackSession {
    #[must_use]
    pub fn redirect_uri(&self) -> String {
        crate::redirect::redirect_uri_text(self.port_number, &self.redirect_path)
    }

    #[must_use]
    pub fn port_number(&self) -> u16 {
        self.port_number.get()
    }
}

impl Drop for LoopbackSession {
    fn drop(&mut self) {
        if self.listener_open {
            self.port.close_listener();
            self.listener_open = false;
        }
    }
}

pub fn begin_loopback(
    redirect_path: &str,
    cancel: &mut dyn FnMut() -> bool,
    mut port: Box<dyn LoopbackPort>,
) -> Result<LoopbackSession, Error> {
    if cancel() {
        return Err(Error::wait_cancelled());
    }
    validate_redirect_path(redirect_path)?;
    let port_number = port.bind_loopback()?;
    Ok(LoopbackSession {
        port,
        port_number,
        redirect_path: redirect_path.to_owned(),
        listener_open: true,
    })
}

pub fn await_callback(
    session: LoopbackSession,
    expected_state: &SecretValue,
    consent_timeout_ms: u64,
    cancel: &mut dyn FnMut() -> bool,
    clock: &dyn Clock,
) -> Result<SecretValue, Error> {
    session.await_one_callback(expected_state, consent_timeout_ms, cancel, clock)
}

impl LoopbackSession {
    fn await_one_callback(
        mut self,
        expected_state: &SecretValue,
        consent_timeout_ms: u64,
        cancel: &mut dyn FnMut() -> bool,
        clock: &dyn Clock,
    ) -> Result<SecretValue, Error> {
        validate_consent_timeout(consent_timeout_ms).map_err(Error::from)?;
        let start = clock.now().map_err(Error::from)?;
        let deadline = compute_deadline(start, consent_timeout_ms)?;

        let mut machine = WaitMachine::new(&self.redirect_path, expected_state);
        let mut state = WaitState::Listening;
        let outcome = loop {
            let event = match state {
                WaitState::Listening => match self.port.accept_until(deadline, cancel) {
                    Accepted::Connection => WaitEvent::Accepted,
                    Accepted::Deadline => WaitEvent::Deadline,
                    Accepted::Cancelled => WaitEvent::Cancelled,
                    Accepted::IoFailed => WaitEvent::AcceptIoFailed,
                },
                WaitState::Reading => match self.port.read_request(deadline, cancel) {
                    ReadOutcome::Complete(bytes) => WaitEvent::RequestBytesComplete(bytes),
                    ReadOutcome::Dropped => {
                        self.port.close_connection();
                        WaitEvent::ConnectionDropped
                    }
                },
            };
            match machine.step_live(event) {
                StepResult::Continue { state: next, response } => {
                    if let Some(response) = response {
                        write_and_close(self.port.as_mut(), response);
                    }
                    state = next;
                }
                StepResult::End { outcome: end, response } => {
                    if let Some(response) = response {
                        let _ = self.port.write_response(&response.to_bytes());
                    }
                    break end;
                }
            }
        };

        drop(self);

        match outcome {
            WaitOutcome::Success(code) => Ok(code),
            WaitOutcome::Timeout => Err(Error::wait_timeout()),
            WaitOutcome::Cancelled => Err(Error::wait_cancelled()),
            WaitOutcome::ListenerIoFailed => Err(Error::listener_io_failed()),
            WaitOutcome::Denied => Err(Error::redirect_denied()),
            WaitOutcome::StateMismatch => Err(Error::state_mismatch()),
            WaitOutcome::Malformed => Err(Error::redirect_malformed()),
        }
    }
}

pub fn close_session(session: LoopbackSession) {
    drop(session);
}

fn write_and_close(port: &mut dyn LoopbackPort, response: Response) {
    let _ = port.write_response(&response.to_bytes());
    port.close_connection();
}

fn compute_deadline(start: Timestamp, consent_timeout_ms: u64) -> Result<Timestamp, Error> {
    let consent =
        i64::try_from(consent_timeout_ms).map_err(|_| unifs_support::Error::invalid_timestamp())?;
    let unix_ms =
        start.unix_ms.checked_add(consent).ok_or_else(unifs_support::Error::invalid_timestamp)?;
    validate_timestamp(unix_ms).map_err(Error::from)
}

fn validate_consent_timeout(ms: u64) -> Result<u64, unifs_support::Error> {
    if (CONSENT_TIMEOUT_MIN_MS..=CONSENT_TIMEOUT_MAX_MS).contains(&ms) {
        Ok(ms)
    } else {
        Err(unifs_support::Error::out_of_range(
            "oauth.consent_timeout",
            CONSENT_TIMEOUT_MIN_MS,
            CONSENT_TIMEOUT_MAX_MS,
        ))
    }
}
