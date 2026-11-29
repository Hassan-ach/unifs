pub trait PersistReporter: Send + Sync {
    fn report(&self, message: &str);
}

pub(crate) struct QuietReporter;

impl PersistReporter for QuietReporter {
    fn report(&self, _message: &str) {}
}
