use std::fmt;

use crate::classify::{classify_request, CallbackOutcome, RequestOutcome};
use crate::pages::Response;
use crate::secret::SecretValue;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitState {
    Listening,

    Reading,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitEvent {
    Accepted,

    RequestBytesComplete(SecretValue),

    ConnectionDropped,

    Deadline,

    Cancelled,

    AcceptIoFailed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitOutcome {
    Timeout,

    Cancelled,

    ListenerIoFailed,

    Denied,

    StateMismatch,

    Malformed,

    Success(SecretValue),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepResult {
    Continue { state: WaitState, response: Option<Response> },
    End { outcome: WaitOutcome, response: Option<Response> },
}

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

    fn expected_state_text(&self) -> &str {
        std::str::from_utf8(self.expected_state.bytes()).unwrap_or("")
    }
}

impl fmt::Debug for WaitContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WaitContext")
            .field("redirect_path", &self.redirect_path)
            .field("expected_state", &"[redacted]")
            .finish()
    }
}

pub struct WaitMachine {
    ctx: WaitContext,
    state: WaitState,
    ended: bool,
}

impl fmt::Debug for WaitMachine {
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

    #[must_use]
    pub fn state(&self) -> Option<WaitState> {
        if self.ended {
            None
        } else {
            Some(self.state)
        }
    }

    pub fn step(&mut self, event: WaitEvent) -> Option<StepResult> {
        if self.ended {
            return None;
        }
        Some(self.step_live(event))
    }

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
            (WaitState::Listening, WaitEvent::Accepted) => (
                Some(WaitState::Reading),
                StepResult::Continue { state: WaitState::Reading, response: None },
            ),

            (WaitState::Listening, WaitEvent::Deadline) => end(WaitOutcome::Timeout, None),

            (WaitState::Listening, WaitEvent::Cancelled) => end(WaitOutcome::Cancelled, None),

            (WaitState::Listening, WaitEvent::AcceptIoFailed) => {
                end(WaitOutcome::ListenerIoFailed, None)
            }

            (WaitState::Listening, WaitEvent::RequestBytesComplete(_))
            | (WaitState::Listening, WaitEvent::ConnectionDropped) => (
                Some(WaitState::Listening),
                StepResult::Continue { state: WaitState::Listening, response: None },
            ),

            (WaitState::Reading, WaitEvent::RequestBytesComplete(bytes)) => {
                let outcome = classify_request(
                    bytes.bytes(),
                    self.ctx.redirect_path(),
                    self.ctx.expected_state_text(),
                );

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

            (WaitState::Reading, WaitEvent::ConnectionDropped) => keep_waiting_none(),
            (WaitState::Reading, WaitEvent::Deadline) => end(WaitOutcome::Timeout, None),
            (WaitState::Reading, WaitEvent::Cancelled) => end(WaitOutcome::Cancelled, None),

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
