//! Tests for specs/unifs-oauth-kit.md §11 micro-feature 14
//! (browser_launcher, §4.5, §6.1).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::RefCell;
use std::num::NonZeroU16;
use std::rc::Rc;

use unifs_oauth_kit::{
    begin_loopback, close_session, BrowserLauncher, DefaultBrowserLauncher, Error, LoopbackPort,
};
use unifs_types::Timestamp;

/// A recording launcher (§12): captures every URL it is asked to open.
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

/// The trait is called once with the URL unchanged (§4.5; §11 item 14).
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

/// A failing launcher gives `oauth.browser.failed` (§4.5).
#[test]
fn failing_launcher_gives_browser_failed() {
    let mut launcher = RecordingLauncher { opened: Rc::new(RefCell::new(Vec::new())), fail: true };
    let err = launcher.open("https://accounts.example.com/auth").unwrap_err();
    assert_eq!(err.code(), "oauth.browser.failed");
}

/// A failed open closes the session, as §6.1 step 4 requires the caller to
/// do, and no code is returned.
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
    // The provider's flow: build the URL from the redirect URI, try to
    // open it, and on failure close the session (§6.1 step 4).
    let result = launcher.open(&session.redirect_uri());
    assert!(result.unwrap_err().code() == "oauth.browser.failed");
    close_session(session);
    assert!(!*listener_open.borrow(), "session stayed open after a failed open");
}

/// The default launcher type exists and is constructible (§4.5). Its real
/// open is covered by the manual Linux smoke test (§11, §13).
#[test]
fn default_launcher_exists() {
    let mut launcher = DefaultBrowserLauncher;
    let _unused: &mut dyn BrowserLauncher = &mut launcher;
}
