use super::*;

use std::io;

fn action(kind: io::ErrorKind) -> AcceptAction {
    classify_accept_error(&io::Error::from(kind))
}

#[test]
fn interrupted_accept_is_retried_immediately() {
    assert_eq!(action(io::ErrorKind::Interrupted), AcceptAction::Retry);
}

#[test]
fn aborted_connection_is_retried_immediately() {
    assert_eq!(action(io::ErrorKind::ConnectionAborted), AcceptAction::Retry);
}

#[cfg(unix)]
#[test]
fn descriptor_exhaustion_backs_off() {
    for errno in [EMFILE, ENFILE] {
        assert_eq!(
            classify_accept_error(&io::Error::from_raw_os_error(errno)),
            AcceptAction::BackOff,
            "errno {errno} must back off"
        );
    }
}

#[test]
fn remaining_errors_are_fatal() {
    for kind in [
        io::ErrorKind::PermissionDenied,
        io::ErrorKind::InvalidInput,
        io::ErrorKind::NotConnected,
        io::ErrorKind::ConnectionReset,
    ] {
        assert_eq!(action(kind), AcceptAction::Fatal, "{kind:?} must be fatal");
    }
}
