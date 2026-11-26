//! The loopback session and its driver loop (specs/unifs-oauth-kit.md
//! §4.3, §6.1, §6.3, §6.4, §6.5).

use std::num::NonZeroU16;

use unifs_support::{validate_timestamp, Clock};
use unifs_types::Timestamp;

use crate::error::Error;
use crate::pages::Response;
use crate::port::{Accepted, LoopbackPort, ReadOutcome};
use crate::redirect::validate_redirect_path;
use crate::secret::SecretValue;
use crate::wait::{StepResult, WaitEvent, WaitMachine, WaitOutcome, WaitState};

/// Allowed consent-timeout range in milliseconds (§8). The value comes from
/// the caller's configuration; the kit enforces the same bounds.
pub const CONSENT_TIMEOUT_DEFAULT_MS: u64 = 300_000;
pub const CONSENT_TIMEOUT_MIN_MS: u64 = 1_000;
pub const CONSENT_TIMEOUT_MAX_MS: u64 = 3_600_000;

/// Allowed cancel-poll interval in milliseconds (§8). The value comes from
/// the caller's configuration; the tokio adapter enforces the same bounds.
pub const CANCEL_POLL_INTERVAL_DEFAULT_MS: u64 = 250;
pub const CANCEL_POLL_INTERVAL_MIN_MS: u64 = 10;
pub const CANCEL_POLL_INTERVAL_MAX_MS: u64 = 5_000;

/// Enforces the cancel-poll-interval bounds of §8.
///
/// # Errors
///
/// `support.config.out_of_range` when the value is outside §8.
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

/// One listening socket bound to 127.0.0.1 with an OS-assigned port, owned
/// by one caller until the wait ends or the session drops (§3, §6.5).
pub struct LoopbackSession {
    port: Box<dyn LoopbackPort>,
    port_number: NonZeroU16,
    redirect_path: String,
    listener_open: bool,
}

impl LoopbackSession {
    /// The redirect URI of this session: `http://127.0.0.1:` + the bound
    /// port + the redirect path (§4.3, §5.3).
    #[must_use]
    pub fn redirect_uri(&self) -> String {
        crate::redirect::redirect_uri_text(self.port_number, &self.redirect_path)
    }

    /// The OS-assigned port of the bound socket (§4.6).
    #[must_use]
    pub fn port_number(&self) -> u16 {
        self.port_number.get()
    }
}

impl Drop for LoopbackSession {
    /// Dropping an open session closes the listener the same way
    /// `close_session` does (§4.3).
    fn drop(&mut self) {
        if self.listener_open {
            self.port.close_listener();
            self.listener_open = false;
        }
    }
}

/// Begins a loopback session (§4.3, §6.4): reads the cancellation check
/// once before binding — a set check returns `oauth.wait.cancelled` and
/// binds nothing — then validates the redirect path, then binds the
/// listening socket with an OS-assigned port.
///
/// # Errors
///
/// `oauth.wait.cancelled`, `oauth.redirect.path_invalid` or
/// `oauth.listener.bind_failed`.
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

/// Awaits the one redirect (§4.3): consumes the session, drives the pure
/// wait state machine of §6.3 over the port, and closes the listener before
/// returning, in every outcome. The deadline is the clock reading at the
/// start plus the consent timeout; a deadline outside the timestamp bounds
/// returns the wrapped support clock error (§6.4).
///
/// # Errors
///
/// `oauth.wait.timeout`, `oauth.wait.cancelled`, `oauth.redirect.denied`,
/// `oauth.redirect.state_mismatch`, `oauth.redirect.malformed`,
/// `oauth.listener.io_failed`, and the wrapped support errors for the
/// consent-timeout bounds and the clock (§7.2, §8).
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
    /// The driver loop of §6.3. The session drops at return, which closes
    /// the listener (§4.3); the outcome is computed first, so the listener
    /// closes before the operation returns.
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
            match state {
                WaitState::Listening => match self.port.accept_until(deadline, cancel) {
                    Accepted::Connection => match machine.step_live(WaitEvent::Accepted) {
                        StepResult::Continue { state: next, .. } => state = next,
                        StepResult::End { outcome, .. } => break outcome,
                    },
                    // Rows 2 to 4 of §6.3: these port outcomes end the wait.
                    Accepted::Deadline => {
                        machine.step_live(WaitEvent::Deadline);
                        break WaitOutcome::Timeout;
                    }
                    Accepted::Cancelled => {
                        machine.step_live(WaitEvent::Cancelled);
                        break WaitOutcome::Cancelled;
                    }
                    Accepted::IoFailed => {
                        machine.step_live(WaitEvent::AcceptIoFailed);
                        break WaitOutcome::ListenerIoFailed;
                    }
                },
                WaitState::Reading => match self.port.read_request(deadline, cancel) {
                    ReadOutcome::Complete(bytes) => {
                        match machine.step_live(WaitEvent::RequestBytesComplete(bytes)) {
                            StepResult::Continue { state: next, response } => {
                                write_and_close(self.port.as_mut(), response);
                                state = next;
                            }
                            StepResult::End { outcome: end, response } => {
                                // The response is written, or the write
                                // fails: the outcome does not change (§6.3).
                                if let Some(response) = response {
                                    let _ = self.port.write_response(&response.to_bytes());
                                }
                                break end;
                            }
                        }
                    }
                    ReadOutcome::Dropped => {
                        self.port.close_connection();
                        match machine.step_live(WaitEvent::ConnectionDropped) {
                            StepResult::Continue { state: next, .. } => state = next,
                            StepResult::End { outcome, .. } => break outcome,
                        }
                    }
                },
            }
        };

        // The listener is closed before the operation returns, in every
        // outcome (§4.3, §6.3); the session drop closes anything left open.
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

/// Writes a keep-waiting response and closes the connection (§6.3 row:
/// response written, or write failed, close connection, back to Listening).
fn write_and_close(port: &mut dyn LoopbackPort, response: Option<Response>) {
    if let Some(response) = response {
        let _ = port.write_response(&response.to_bytes());
    }
    port.close_connection();
}

/// The deadline is the clock reading plus the consent timeout, validated
/// against the timestamp bounds of specs/unifs-types.md §5.3 (§6.4).
fn compute_deadline(start: Timestamp, consent_timeout_ms: u64) -> Result<Timestamp, Error> {
    let consent =
        i64::try_from(consent_timeout_ms).map_err(|_| unifs_support::Error::invalid_timestamp())?;
    let unix_ms =
        start.unix_ms.checked_add(consent).ok_or_else(unifs_support::Error::invalid_timestamp)?;
    validate_timestamp(unix_ms).map_err(Error::from)
}

/// Enforces the consent-timeout bounds of §8.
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
