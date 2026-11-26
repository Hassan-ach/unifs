//! Fixed response pages and full HTTP responses (specs/unifs-oauth-kit.md
//! §4.4, §5.7).
//!
//! The pages are fixed bytes embedded from the test fixtures, which are the
//! single source of truth (§12). No response contains a value from the
//! request, so the pages cannot carry injected markup.

/// The fixed success page shown after a verified callback (§5.7).
#[must_use]
pub fn success_page() -> &'static [u8] {
    include_bytes!("../tests/fixtures/success_page.html")
}

/// The fixed failure page shown after a denied or malformed callback (§5.7).
#[must_use]
pub fn failure_page() -> &'static [u8] {
    include_bytes!("../tests/fixtures/failure_page.html")
}

/// The response §5.7 prescribes for one classification outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Response {
    /// 200 with the success page.
    SuccessPage,
    /// 400 with the failure page.
    FailurePage,
    /// 404 empty: path mismatch, wait continues.
    NotFound,
    /// 405 empty: method other than GET, wait continues.
    MethodNotAllowed,
    /// 400 empty: malformed request line or header block, wait continues.
    BadRequest,
}

/// Which fixed shape a response has; equals the variant itself (§5.7).
pub type ResponseKind = Response;

impl Response {
    /// Maps one classification outcome to its response (§5.7, §6.2).
    #[must_use]
    pub fn for_outcome(outcome: &crate::classify::RequestOutcome) -> Self {
        use crate::classify::{CallbackOutcome, RequestOutcome};
        match outcome {
            RequestOutcome::Malformed => Self::BadRequest,
            RequestOutcome::NotGet => Self::MethodNotAllowed,
            RequestOutcome::WrongPath => Self::NotFound,
            RequestOutcome::Callback(CallbackOutcome::Malformed) => Self::FailurePage,
            RequestOutcome::Callback(CallbackOutcome::Denied) => Self::FailurePage,
            RequestOutcome::Callback(CallbackOutcome::StateMismatch) => Self::FailurePage,
            RequestOutcome::Callback(CallbackOutcome::Success(_)) => Self::SuccessPage,
        }
    }

    /// Which fixed shape this response has.
    #[must_use]
    pub fn kind(self) -> Self {
        self
    }

    /// The exact status line of §5.7.
    #[must_use]
    fn status_line(self) -> &'static str {
        match self {
            Self::SuccessPage => "HTTP/1.1 200 OK\r\n",
            Self::FailurePage => "HTTP/1.1 400 Bad Request\r\n",
            Self::NotFound => "HTTP/1.1 404 Not Found\r\n",
            Self::MethodNotAllowed => "HTTP/1.1 405 Method Not Allowed\r\n",
            Self::BadRequest => "HTTP/1.1 400 Bad Request\r\n",
        }
    }

    /// The headers of §5.7 in the prescribed order.
    #[must_use]
    fn headers(self) -> String {
        match self {
            Self::SuccessPage | Self::FailurePage => format!(
                "Content-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n",
                self.body().len()
            ),
            Self::NotFound | Self::BadRequest => {
                "Content-Length: 0\r\nConnection: close\r\n".to_owned()
            }
            Self::MethodNotAllowed => {
                "Content-Length: 0\r\nConnection: close\r\nAllow: GET\r\n".to_owned()
            }
        }
    }

    /// The body bytes of §5.7: the fixed pages, or nothing.
    #[must_use]
    fn body(self) -> &'static [u8] {
        match self {
            Self::SuccessPage => success_page(),
            Self::FailurePage => failure_page(),
            Self::NotFound | Self::MethodNotAllowed | Self::BadRequest => &[],
        }
    }

    /// The whole response as it goes onto the connection (§5.7).
    #[must_use]
    pub fn to_bytes(self) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(self.status_line().as_bytes());
        bytes.extend_from_slice(self.headers().as_bytes());
        bytes.extend_from_slice(b"\r\n");
        bytes.extend_from_slice(self.body());
        bytes
    }
}
