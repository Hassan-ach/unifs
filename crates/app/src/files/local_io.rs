use crate::error::AppError;

pub(super) struct LocalSource {
    prefix: Vec<u8>,
    position: usize,
    handle: Box<dyn crate::ports::ReadHandle>,
    failure: Option<AppError>,
}

impl LocalSource {
    pub(super) fn new(prefix: Vec<u8>, handle: Box<dyn crate::ports::ReadHandle>) -> Self {
        Self { prefix, position: 0, handle, failure: None }
    }

    pub(super) fn take_failure(&mut self) -> Option<AppError> {
        self.failure.take()
    }
}

impl storage::PlaintextSource for LocalSource {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, storage::Error> {
        if self.position < self.prefix.len() {
            let remaining =
                self.prefix.get(self.position..).ok_or(storage::Error::InvalidLayout)?;
            let length = remaining.len().min(out.len());
            let destination = out.get_mut(..length).ok_or(storage::Error::InvalidLayout)?;
            let source = remaining.get(..length).ok_or(storage::Error::InvalidLayout)?;
            destination.copy_from_slice(source);
            self.position += length;
            return Ok(length);
        }
        match self.handle.read(out) {
            Ok(read) => Ok(read),
            Err(error) => {
                self.failure = Some(error);
                Err(storage::Error::SourceFailed)
            }
        }
    }
}

pub(super) struct LocalSink {
    handle: Box<dyn crate::ports::WriteHandle>,
    failure: Option<AppError>,
}

impl LocalSink {
    pub(super) fn new(handle: Box<dyn crate::ports::WriteHandle>) -> Self {
        Self { handle, failure: None }
    }

    pub(super) fn take_failure(&mut self) -> Option<AppError> {
        self.failure.take()
    }

    pub(super) fn finish(self) -> Result<(), AppError> {
        self.handle.finish()
    }
}

impl storage::PlaintextSink for LocalSink {
    fn write(&mut self, bytes: &[u8]) -> Result<(), storage::Error> {
        match self.handle.write_all(bytes) {
            Ok(()) => Ok(()),
            Err(error) => {
                self.failure = Some(error);
                Err(storage::Error::SinkFailed)
            }
        }
    }
}
