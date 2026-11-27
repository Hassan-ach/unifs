use unifs_types::{Error, ErrorKind};

pub trait ErrorKindOf {
    fn error_kind_of(&self) -> ErrorKind;
}

impl ErrorKindOf for Error {
    fn error_kind_of(&self) -> ErrorKind {
        self.error_kind()
    }
}
