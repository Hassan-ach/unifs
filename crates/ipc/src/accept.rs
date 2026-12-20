use std::io;
use std::time::Duration;

pub(crate) const ACCEPT_BACKOFF: Duration = Duration::from_millis(100);

#[cfg(unix)]
const ENFILE: i32 = 23;
#[cfg(unix)]
const EMFILE: i32 = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AcceptAction {
    Retry,
    BackOff,
    Fatal,
}

pub(crate) fn classify_accept_error(error: &io::Error) -> AcceptAction {
    match error.kind() {
        io::ErrorKind::Interrupted | io::ErrorKind::ConnectionAborted => AcceptAction::Retry,
        _ if is_descriptor_exhaustion(error) => AcceptAction::BackOff,
        _ => AcceptAction::Fatal,
    }
}

#[cfg(unix)]
fn is_descriptor_exhaustion(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(ENFILE) | Some(EMFILE))
}

#[cfg(not(unix))]
fn is_descriptor_exhaustion(_error: &io::Error) -> bool {
    false
}

#[cfg(test)]
mod tests;
