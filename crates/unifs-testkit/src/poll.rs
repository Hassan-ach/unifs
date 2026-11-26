//! Single-poll driving for immediately ready futures (specs/unifs-testkit.md §4.3).

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

use crate::error::Error;

/// Polls `future` at most once. A first poll that is ready yields the output; a
/// pending future is reported as `testkit.contract.pending` and is never polled again.
pub fn poll_once<T>(mut future: Pin<Box<dyn Future<Output = T> + Send + '_>>) -> Result<T, Error> {
    let waker = Waker::noop();
    let mut context = Context::from_waker(waker);
    match future.as_mut().poll(&mut context) {
        Poll::Ready(output) => Ok(output),
        Poll::Pending => Err(Error::Pending),
    }
}
