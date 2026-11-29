use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

use crate::error::Error;

pub fn poll_once<T>(mut future: Pin<Box<dyn Future<Output = T> + Send + '_>>) -> Result<T, Error> {
    let waker = Waker::noop();
    let mut context = Context::from_waker(waker);
    match future.as_mut().poll(&mut context) {
        Poll::Ready(output) => Ok(output),
        Poll::Pending => Err(Error::Pending),
    }
}
