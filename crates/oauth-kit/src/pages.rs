#[must_use]
pub fn success_page() -> &'static [u8] {
    include_bytes!("../tests/fixtures/success_page.html")
}

#[must_use]
pub fn failure_page() -> &'static [u8] {
    include_bytes!("../tests/fixtures/failure_page.html")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Response {
    SuccessPage,

    FailurePage,

    NotFound,

    MethodNotAllowed,

    BadRequest,
}

impl Response {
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

    #[must_use]
    fn body(self) -> &'static [u8] {
        match self {
            Self::SuccessPage => success_page(),
            Self::FailurePage => failure_page(),
            Self::NotFound | Self::MethodNotAllowed | Self::BadRequest => &[],
        }
    }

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
