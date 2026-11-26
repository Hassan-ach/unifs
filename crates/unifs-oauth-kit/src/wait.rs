//! The pure wait state machine (specs/unifs-oauth-kit.md §6.3, §6.4).
//!
//! The wait has two live states, Listening and Reading, and one end state.
//! Events are processed one at a time in arrival order. Decision logic is
//! pure; I/O lives only in the loopback port (§1.2, §4.6).

use std::fmt;

use crate::classify::{classify_request, CallbackOutcome, RequestOutcome};
use crate::pages::Response;
use crate::secret::SecretValue;

/// Live states of the wait (§6.3). The end state is modelled by the machine
/// returning nothing after an end outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitState {
    /// Waiting for a connection on the listener.
    Listening,
    /// Reading the request bytes of one accepted connection.
    Reading,
}

/// One event of the wait, in arrival order (§6.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitEvent {
    /// A connection was accepted.
    Accepted,
    /// The request bytes of the current connection are complete, up to the
    /// blank line or the read limit (§5.4). The bytes carry the request
    /// target, so they are a secret value: redacted and wiped (§9).
    RequestBytesComplete(SecretValue),
    /// The current connection was dropped: EOF, read failure, deadline or
    /// cancellation during read (§6.3).
    ConnectionDropped,
    /// The deadline was reached.
    Deadline,
    /// Cancellation was observed.
    Cancelled,
    /// Accept failed on the listener.
    AcceptIoFailed,
}

/// How the wait ends (§6.3). Success carries the authorization code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitOutcome {
    /// §6.3: deadline reached.
    Timeout,
    /// §6.3: cancellation observed.
    Cancelled,
    /// §6.3: accept I/O failure.
    ListenerIoFailed,
    /// §6.2 rule 6.
    Denied,
    /// §6.2 rules 5 and 7.
    StateMismatch,
    /// §6.2 rule 4.
    Malformed,
    /// §6.2 rule 8; the code was received and its state verified.
    Success(SecretValue),
}

/// One transition result: where the machine goes and which response the
/// driver must write before it continues or ends (§6.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepResult {
    Continue { state: WaitState, response: Option<Response> },
    End { outcome: WaitOutcome, response: Option<Response> },
}

/// Fixed inputs of the classification inside the machine (§4.4). The
/// expected state is kept only as a secret value, so it is wiped on drop and
/// never rendered (§9).
#[derive(PartialEq, Eq)]
pub struct WaitContext {
    redirect_path: String,
    expected_state: SecretValue,
}

impl WaitContext {
    #[must_use]
    pub fn new(redirect_path: &str, expected_state: &SecretValue) -> Self {
        Self { redirect_path: redirect_path.to_owned(), expected_state: expected_state.clone() }
    }

    #[must_use]
    pub fn redirect_path(&self) -> &str {
        &self.redirect_path
    }

    /// The expected state as text, for the comparison of §4.2. A value that
    /// is not UTF-8 can never match a UTF-8 request, and the empty text
    /// always fails the comparison, so it compares as empty.
    fn expected_state_text(&self) -> &str {
        std::str::from_utf8(self.expected_state.bytes()).unwrap_or("")
    }
}

impl fmt::Debug for WaitContext {
    /// Every field except the state; the state is a secret (§9).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WaitContext")
            .field("redirect_path", &self.redirect_path)
            .field("expected_state", &"[redacted]")
            .finish()
    }
}

/// The wait state machine (§6.3). After an end outcome every event is
/// ignored and produces no effect.
pub struct WaitMachine {
    ctx: WaitContext,
    state: WaitState,
    ended: bool,
}

impl fmt::Debug for WaitMachine {
    /// The machine carries the context, which renders the state redacted
    /// (§9); no other field is secret.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WaitMachine")
            .field("ctx", &self.ctx)
            .field("state", &self.state)
            .field("ended", &self.ended)
            .finish()
    }
}

impl WaitMachine {
    #[must_use]
    pub fn new(redirect_path: &str, expected_state: &SecretValue) -> Self {
        Self {
            ctx: WaitContext::new(redirect_path, expected_state),
            state: WaitState::Listening,
            ended: false,
        }
    }

    /// Current live state, or `None` once the wait has ended (§6.3).
    #[must_use]
    pub fn state(&self) -> Option<WaitState> {
        if self.ended {
            None
        } else {
            Some(self.state)
        }
    }

    /// Processes one event in arrival order (§6.3). Returns `None` after the
    /// wait has ended: no event is processed and no further bytes are read
    /// or written.
    pub fn step(&mut self, event: WaitEvent) -> Option<StepResult> {
        if self.ended {
            return None;
        }
        Some(self.step_live(event))
    }

    /// Processes one event in a live state (§6.3). The driver calls this
    /// only while `state()` is `Some`; every call returns a result, so the
    /// driver always has an outcome to end the loop with.
    pub(crate) fn step_live(&mut self, event: WaitEvent) -> StepResult {
        let (next, result) = self.transition(self.state, event);
        match next {
            Some(next) => self.state = next,
            None => self.ended = true,
        }
        result
    }

    fn transition(
        &mut self,
        state: WaitState,
        event: WaitEvent,
    ) -> (Option<WaitState>, StepResult) {
        match (state, event) {
            // Row 1: a connection accepted moves to Reading.
            (WaitState::Listening, WaitEvent::Accepted) => (
                Some(WaitState::Reading),
                StepResult::Continue { state: WaitState::Reading, response: None },
            ),
            // Row 2: deadline reached closes the listener.
            (WaitState::Listening, WaitEvent::Deadline) => end(WaitOutcome::Timeout, None),
            // Row 3: cancellation observed closes the listener.
            (WaitState::Listening, WaitEvent::Cancelled) => end(WaitOutcome::Cancelled, None),
            // Row 4: accept I/O failure closes the listener.
            (WaitState::Listening, WaitEvent::AcceptIoFailed) => {
                end(WaitOutcome::ListenerIoFailed, None)
            }
            // The driver never generates these rows: request bytes and
            // connection drops belong to a connection, which exists only
            // after an accept. Ignored, state unchanged (§6.3).
            (WaitState::Listening, WaitEvent::RequestBytesComplete(_))
            | (WaitState::Listening, WaitEvent::ConnectionDropped) => (
                Some(WaitState::Listening),
                StepResult::Continue { state: WaitState::Listening, response: None },
            ),
            // Row 5: request bytes complete classify per §6.2.
            (WaitState::Reading, WaitEvent::RequestBytesComplete(bytes)) => {
                let outcome = classify_request(
                    bytes.bytes(),
                    self.ctx.redirect_path(),
                    self.ctx.expected_state_text(),
                );
                // One mapping from classification to response (§5.7, §6.2).
                let response = Response::for_outcome(&outcome);
                match outcome {
                    RequestOutcome::Malformed
                    | RequestOutcome::NotGet
                    | RequestOutcome::WrongPath => keep_waiting(response),
                    RequestOutcome::Callback(callback) => match callback {
                        CallbackOutcome::Malformed => end(WaitOutcome::Malformed, Some(response)),
                        CallbackOutcome::Denied => end(WaitOutcome::Denied, Some(response)),
                        CallbackOutcome::StateMismatch => {
                            end(WaitOutcome::StateMismatch, Some(response))
                        }
                        CallbackOutcome::Success(code) => {
                            end(WaitOutcome::Success(code), Some(response))
                        }
                    },
                }
            }
            // Row 6: a dropped connection goes back to Listening, unless the
            // deadline or cancellation event itself ends the wait.
            (WaitState::Reading, WaitEvent::ConnectionDropped) => keep_waiting_none(),
            (WaitState::Reading, WaitEvent::Deadline) => end(WaitOutcome::Timeout, None),
            (WaitState::Reading, WaitEvent::Cancelled) => end(WaitOutcome::Cancelled, None),
            // The driver only accepts while Listening and only reports accept
            // failures while Listening, so these rows keep the state.
            (WaitState::Reading, WaitEvent::AcceptIoFailed) => keep_waiting_none(),
            (WaitState::Reading, WaitEvent::Accepted) => (
                Some(WaitState::Reading),
                StepResult::Continue { state: WaitState::Reading, response: None },
            ),
        }
    }
}

fn end(outcome: WaitOutcome, response: Option<Response>) -> (Option<WaitState>, StepResult) {
    (None, StepResult::End { outcome, response })
}

fn keep_waiting(response: Response) -> (Option<WaitState>, StepResult) {
    (
        Some(WaitState::Listening),
        StepResult::Continue { state: WaitState::Listening, response: Some(response) },
    )
}

fn keep_waiting_none() -> (Option<WaitState>, StepResult) {
    (
        Some(WaitState::Listening),
        StepResult::Continue { state: WaitState::Listening, response: None },
    )
}
