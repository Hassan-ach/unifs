use std::sync::Arc;

use protocol::{
    Command, CommandEnvelope, CommandHandle, CoreHandle, ErrorDto, ProtocolError, Query,
    QueryHandle,
};

use crate::error::Error as UiError;
use crate::ports::IdentifierSource;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    Ui(UiError),
    Bus(Box<ErrorDto>),
}

impl Failure {
    pub fn message(&self) -> &'static str {
        match self {
            Self::Ui(error) => error.message(),
            Self::Bus(error) => crate::catalog::message_for(error),
        }
    }

    pub fn source_label(&self) -> &'static str {
        match self {
            Self::Ui(_) => "ui",
            Self::Bus(_) => "bus",
        }
    }

    pub fn code(&self) -> &str {
        match self {
            Self::Ui(error) => error.code(),
            Self::Bus(error) => error.code.as_str(),
        }
    }

    pub fn kind(&self) -> types::ErrorKind {
        match self {
            Self::Ui(error) => error.kind(),
            Self::Bus(error) => error.kind,
        }
    }

    pub fn protocol(error: ProtocolError) -> Self {
        Self::Bus(Box::new(ErrorDto::from_protocol_error(error)))
    }
}

#[derive(Debug)]
pub struct Submission {
    pub request_id: types::RequestId,
    pub handle: CommandHandle,
}

#[derive(Clone)]
pub struct Bus {
    core: CoreHandle,
    identifiers: Arc<dyn IdentifierSource>,
}

impl Bus {
    pub fn new(core: CoreHandle, identifiers: Arc<dyn IdentifierSource>) -> Self {
        Self { core, identifiers }
    }

    pub fn protocol_version(&self) -> protocol::ProtocolVersion {
        self.core.protocol_version()
    }

    pub fn submit(&self, command: Command) -> Result<Submission, Failure> {
        let request_id = self.identifiers.next_request_id().map_err(Failure::Ui)?;
        let envelope = CommandEnvelope::new(request_id, command);
        self.enqueue(envelope, request_id)
    }

    pub fn submit_with_id(
        &self,
        request_id: types::RequestId,
        command: Command,
    ) -> Result<Submission, Failure> {
        self.enqueue(CommandEnvelope::new(request_id, command), request_id)
    }

    fn enqueue(
        &self,
        envelope: CommandEnvelope,
        request_id: types::RequestId,
    ) -> Result<Submission, Failure> {
        let mut attempt = 0;
        loop {
            attempt += 1;
            match self.core.submit(envelope.clone()) {
                Ok(handle) => return Ok(Submission { request_id, handle }),
                Err(ProtocolError::CommandBusFull) if attempt == 1 => continue,
                Err(error) => {
                    return Err(Failure::Bus(Box::new(ErrorDto::from_protocol_error(error))))
                }
            }
        }
    }

    pub fn query(&self, query: Query) -> Result<QueryHandle, Failure> {
        let mut attempt = 0;
        loop {
            attempt += 1;
            match self.core.query(query.clone()) {
                Ok(handle) => return Ok(handle),
                Err(ProtocolError::QueryBusFull) if attempt == 1 => continue,
                Err(error) => {
                    return Err(Failure::Bus(Box::new(ErrorDto::from_protocol_error(error))))
                }
            }
        }
    }

    pub fn handle(&self) -> CoreHandle {
        self.core.clone()
    }
}

#[cfg(test)]
mod tests;
