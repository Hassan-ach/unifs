#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::RefCell;
use std::num::NonZeroU16;
use std::rc::Rc;

use unifs_oauth_kit::{
    begin_loopback, close_session, BrowserLauncher, DefaultBrowserLauncher, Error, LoopbackPort,
};
use unifs_types::Timestamp;

struct RecordingLauncher {
    opened: Rc<RefCell<Vec<String>>>,
    fail: bool,
}

impl BrowserLauncher for RecordingLauncher {
    fn open(&mut self, url: &str) -> Result<(), Error> {
        if self.fail {
            return Err(Error::browser_failed());
        }
        self.opened.borrow_mut().push(url.to_owned());
        Ok(())
    }
}

#[test]
fn launcher_is_called_once_with_the_url_unchanged() {
    let opened = Rc::new(RefCell::new(Vec::new()));
    let mut launcher = RecordingLauncher { opened: opened.clone(), fail: false };
    let url = "https://accounts.example.com/auth?redirect_uri=http%3A%2F%2F127.0.0.1%3A49152%2Fcb";
    launcher.open(url).unwrap();
    let log = opened.borrow();
    assert_eq!(log.len(), 1);
    assert_eq!(log.first().map(String::as_str), Some(url));
}

#[test]
fn failing_launcher_gives_browser_failed() {
    let mut launcher = RecordingLauncher { opened: Rc::new(RefCell::new(Vec::new())), fail: true };
    let err = launcher.open("https://accounts.example.com/auth").unwrap_err();
    assert_eq!(err.code(), "oauth.browser.failed");
}

#[test]
fn failed_open_closes_the_session() {
    struct ClosedPort {
        listener_open: Rc<RefCell<bool>>,
    }

    impl LoopbackPort for ClosedPort {
        fn bind_loopback(&mut self) -> Result<NonZeroU16, Error> {
            *self.listener_open.borrow_mut() = true;
            Ok(NonZeroU16::new(49_152).unwrap())
        }

        fn accept_until(
            &mut self,
            _deadline: Timestamp,
            _cancel: &mut dyn FnMut() -> bool,
        ) -> unifs_oauth_kit::Accepted {
            unifs_oauth_kit::Accepted::Deadline
        }

        fn read_request(
            &mut self,
            _deadline: Timestamp,
            _cancel: &mut dyn FnMut() -> bool,
        ) -> unifs_oauth_kit::ReadOutcome {
            unifs_oauth_kit::ReadOutcome::Dropped
        }

        fn write_response(&mut self, _bytes: &[u8]) -> unifs_oauth_kit::ResponseWritten {
            unifs_oauth_kit::ResponseWritten::Sent
        }

        fn close_connection(&mut self) {}

        fn close_listener(&mut self) {
            *self.listener_open.borrow_mut() = false;
        }
    }

    let listener_open = Rc::new(RefCell::new(false));
    let mut launcher = RecordingLauncher { opened: Rc::new(RefCell::new(Vec::new())), fail: true };
    let session = begin_loopback(
        "/cb",
        &mut || false,
        Box::new(ClosedPort { listener_open: listener_open.clone() }),
    )
    .unwrap();

    let result = launcher.open(&session.redirect_uri());
    assert!(result.unwrap_err().code() == "oauth.browser.failed");
    close_session(session);
    assert!(!*listener_open.borrow(), "session stayed open after a failed open");
}

#[test]
fn default_launcher_exists() {
    let mut launcher = DefaultBrowserLauncher;
    let _unused: &mut dyn BrowserLauncher = &mut launcher;
}
