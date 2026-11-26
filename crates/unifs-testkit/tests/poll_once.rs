#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §4.3, §7.1, §7.2: poll_once returns an immediately ready output, and a
//! pending future is reported as `testkit.contract.pending` after one poll.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::Poll;

use unifs_testkit::{kind_of, poll_once};
use unifs_types::ErrorKind;

type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// A future that is never ready and counts every poll.
struct AlwaysPending {
    polls: Arc<AtomicUsize>,
}

impl Future for AlwaysPending {
    type Output = ();

    fn poll(self: Pin<&mut Self>, _cx: &mut std::task::Context<'_>) -> Poll<()> {
        self.polls.fetch_add(1, Ordering::SeqCst);
        Poll::Pending
    }
}

#[test]
fn an_immediately_ready_output_is_returned() {
    let future: BoxFuture<u8> = Box::pin(std::future::ready(7));
    assert_eq!(poll_once(future).expect("the first poll is ready"), 7);
}

#[test]
fn a_ready_result_error_passes_through_as_the_output() {
    let future: BoxFuture<Result<u8, i32>> = Box::pin(std::future::ready(Err(5)));
    assert_eq!(poll_once(future).expect("the first poll is ready"), Err(5));
}

#[test]
fn a_pending_future_is_polled_once_and_reports_pending() {
    let polls = Arc::new(AtomicUsize::new(0));
    let future: BoxFuture<()> = Box::pin(AlwaysPending { polls: Arc::clone(&polls) });

    let error = poll_once(future).expect_err("a pending future is an error");
    assert_eq!(error.code(), "testkit.contract.pending");
    assert_eq!(error.detail(), "pending");
    assert_eq!(polls.load(Ordering::SeqCst), 1, "a second poll never happens");
}

#[test]
fn pending_is_a_bug_and_shows_only_the_code_and_detail() {
    let future: BoxFuture<()> = Box::pin(AlwaysPending { polls: Arc::new(AtomicUsize::new(0)) });
    let error = poll_once(future).expect_err("pending");
    assert_eq!(kind_of(&error), ErrorKind::Bug);
    assert_eq!(format!("{error}"), "testkit.contract.pending pending");
    assert_eq!(format!("{error:?}"), "testkit.contract.pending pending");
}
