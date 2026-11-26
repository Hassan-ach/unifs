//! Generic PKCE, state, loopback listener, default browser launcher.
//!
//! Detailed behavior: [specs/unifs-oauth-kit.md](../../specs/unifs-oauth-kit.md).
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
#![forbid(unsafe_code)]

mod base64url;
mod classify;
mod default_port;
mod error;
mod launcher;
mod pages;
mod pkce;
mod port;
mod query;
mod redirect;
mod secret;
mod session;
mod state;
mod wait;

pub use base64url::base64url_no_pad;
pub use classify::{classify_request, CallbackOutcome, RequestOutcome};
pub use default_port::{default_loopback_port, TokioLoopbackPort};
pub use error::{Error, ErrorDetail, REDIRECT_PATH_MAX};
pub use launcher::{close_session, BrowserLauncher, DefaultBrowserLauncher};
pub use pages::{failure_page, success_page, Response, ResponseKind};
pub use pkce::{challenge_of, generate_pkce};
pub use port::{Accepted, LoopbackPort, ReadOutcome, ResponseWritten};
pub use query::{decode_form_component, MalformedComponent};
pub use redirect::{build_redirect_uri, validate_redirect_path};
pub use secret::SecretValue;
pub use session::{
    await_callback, begin_loopback, validate_cancel_poll_interval, LoopbackSession,
    CANCEL_POLL_INTERVAL_DEFAULT_MS, CANCEL_POLL_INTERVAL_MAX_MS, CANCEL_POLL_INTERVAL_MIN_MS,
    CONSENT_TIMEOUT_DEFAULT_MS, CONSENT_TIMEOUT_MAX_MS, CONSENT_TIMEOUT_MIN_MS,
};
pub use state::{generate_state, states_match};
pub use unifs_support::ErrorKindOf;
pub use wait::{code_of, StepResult, WaitContext, WaitEvent, WaitMachine, WaitOutcome, WaitState};
