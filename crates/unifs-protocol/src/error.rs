use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use unifs_types::{AccountId, ErrorKind, NodeId, RequestId, VaultId};

const ERROR_CODE_MAX_LEN: usize = 96;
const CONTEXT_TOKEN_MAX_LEN: usize = 64;

fn valid_token(value: &str, max_len: usize) -> bool {
    !value.is_empty()
        && value.len() <= max_len
        && value.split('.').all(|segment| {
            !segment.is_empty()
                && segment.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || byte == b'_'
                        || byte == b'-'
                })
        })
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ErrorCode(String);

impl ErrorCode {
    pub fn new(value: impl Into<String>) -> Result<Self, ProtocolError> {
        let value = value.into();
        if valid_token(&value, ERROR_CODE_MAX_LEN) {
            Ok(Self(value))
        } else {
            Err(ProtocolError::InvalidErrorCode)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn trusted(value: &'static str) -> Self {
        Self(value.to_owned())
    }
}

impl fmt::Debug for ErrorCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Serialize for ErrorCode {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for ErrorCode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::new(value).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ContextToken(String);

impl ContextToken {
    pub fn new(value: impl Into<String>) -> Result<Self, ProtocolError> {
        let value = value.into();
        if valid_token(&value, CONTEXT_TOKEN_MAX_LEN) {
            Ok(Self(value))
        } else {
            Err(ProtocolError::InvalidContextToken)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ContextToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl fmt::Display for ContextToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Serialize for ContextToken {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for ContextToken {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::new(value).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorContext {
    pub account_id: Option<AccountId>,
    pub node_id: Option<NodeId>,
    pub vault_id: Option<VaultId>,
    pub request_id: Option<RequestId>,
    pub field: Option<ContextToken>,
    pub retry_after_ms: Option<u64>,
    pub count: Option<u64>,
}

impl ErrorContext {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_account_id(mut self, account_id: AccountId) -> Self {
        self.account_id = Some(account_id);
        self
    }

    pub fn with_node_id(mut self, node_id: NodeId) -> Self {
        self.node_id = Some(node_id);
        self
    }

    pub fn with_vault_id(mut self, vault_id: VaultId) -> Self {
        self.vault_id = Some(vault_id);
        self
    }

    pub fn with_request_id(mut self, request_id: RequestId) -> Self {
        self.request_id = Some(request_id);
        self
    }

    pub fn with_field(mut self, field: ContextToken) -> Self {
        self.field = Some(field);
        self
    }

    pub fn with_retry_after_ms(mut self, retry_after_ms: u64) -> Self {
        self.retry_after_ms = Some(retry_after_ms);
        self
    }

    pub fn with_count(mut self, count: u64) -> Self {
        self.count = Some(count);
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorDto {
    pub code: ErrorCode,
    pub kind: ErrorKind,
    pub context: ErrorContext,
}

impl ErrorDto {
    pub fn new(code: ErrorCode, kind: ErrorKind, context: ErrorContext) -> Self {
        Self { code, kind, context }
    }

    pub fn from_protocol_error(error: ProtocolError) -> Self {
        let mut context = ErrorContext::new();
        if let ProtocolError::EventStreamOverflowed { skipped } = error {
            context = context.with_count(skipped);
        }
        Self::new(ErrorCode::trusted(error.code()), error.kind(), context)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProtocolError {
    #[error("protocol.error_code.invalid")]
    InvalidErrorCode,
    #[error("protocol.context_token.invalid")]
    InvalidContextToken,
    #[error("protocol.progress_rate.invalid")]
    InvalidProgressRate,
    #[error("protocol.bus.command.full")]
    CommandBusFull,
    #[error("protocol.bus.command.closed")]
    CommandBusClosed,
    #[error("protocol.bus.query.full")]
    QueryBusFull,
    #[error("protocol.bus.query.closed")]
    QueryBusClosed,
    #[error("protocol.bus.query.reply_closed")]
    QueryReplyClosed,
    #[error("protocol.bus.query.stream_closed")]
    QueryStreamClosed,
    #[error("protocol.bus.request_stream.closed")]
    RequestStreamClosed,
    #[error("protocol.bus.event_stream.closed")]
    EventStreamClosed,
    #[error("protocol.bus.event_stream.overflowed")]
    EventStreamOverflowed { skipped: u64 },
}

impl ProtocolError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidErrorCode => "protocol.error_code.invalid",
            Self::InvalidContextToken => "protocol.context_token.invalid",
            Self::InvalidProgressRate => "protocol.progress_rate.invalid",
            Self::CommandBusFull => "protocol.bus.command.full",
            Self::CommandBusClosed => "protocol.bus.command.closed",
            Self::QueryBusFull => "protocol.bus.query.full",
            Self::QueryBusClosed => "protocol.bus.query.closed",
            Self::QueryReplyClosed => "protocol.bus.query.reply_closed",
            Self::QueryStreamClosed => "protocol.bus.query.stream_closed",
            Self::RequestStreamClosed => "protocol.bus.request_stream.closed",
            Self::EventStreamClosed => "protocol.bus.event_stream.closed",
            Self::EventStreamOverflowed { .. } => "protocol.bus.event_stream.overflowed",
        }
    }

    pub fn kind(&self) -> ErrorKind {
        match self {
            Self::InvalidErrorCode | Self::InvalidContextToken => ErrorKind::Bug,
            Self::InvalidProgressRate => ErrorKind::UserActionRequired,
            Self::CommandBusFull | Self::QueryBusFull | Self::QueryReplyClosed => {
                ErrorKind::Transient
            }
            Self::CommandBusClosed
            | Self::QueryBusClosed
            | Self::QueryStreamClosed
            | Self::RequestStreamClosed
            | Self::EventStreamClosed => ErrorKind::Bug,
            Self::EventStreamOverflowed { .. } => ErrorKind::Transient,
        }
    }
}
