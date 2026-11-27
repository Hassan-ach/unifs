#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{decoded, round_trip};
use unifs_protocol::{ContextToken, ErrorCode, ErrorContext, ErrorDto, ProtocolError};
use unifs_types::{AccountId, ErrorKind, NodeId, RequestId, VaultId};

fn account_id() -> AccountId {
    AccountId::parse_str("11111111-1111-4111-8111-111111111111").unwrap()
}

fn node_id() -> NodeId {
    NodeId::parse_str("22222222-2222-4222-8222-222222222222").unwrap()
}

fn vault_id() -> VaultId {
    VaultId::parse_str("33333333-3333-4333-8333-333333333333").unwrap()
}

fn request_id() -> RequestId {
    RequestId::parse_str("44444444-4444-4444-8444-444444444444").unwrap()
}

#[test]
fn valid_error_code_is_preserved() {
    let code = ErrorCode::new("protocol.bus.command.closed").unwrap();
    assert_eq!(code.as_str(), "protocol.bus.command.closed");
    assert_eq!(format!("{code}"), "protocol.bus.command.closed");
    assert_eq!(format!("{code:?}"), "protocol.bus.command.closed");
}

#[test]
fn invalid_error_codes_are_rejected() {
    let too_long = "a".repeat(97);
    for text in [
        "",
        "Protocol.Bus",
        "protocol bus",
        "protocol/bus",
        "protocol..closed",
        "protocol.bus.",
        too_long.as_str(),
    ] {
        assert_eq!(ErrorCode::new(text), Err(ProtocolError::InvalidErrorCode), "accepted {text:?}");
    }
}

#[test]
fn error_codes_are_validated_on_decode() {
    let mut bytes = Vec::new();
    ciborium::into_writer("Provider said: no", &mut bytes).unwrap();
    assert!(ciborium::from_reader::<ErrorCode, _>(bytes.as_slice()).is_err());

    let valid = ErrorCode::new("protocol.bus.closed").unwrap();
    round_trip(&valid);
    assert_eq!(decoded::<ErrorCode>(&valid).as_str(), "protocol.bus.closed");
}

#[test]
fn valid_context_tokens_are_accepted() {
    for text in ["node_id", "sync.state", "retry-after", "count2"] {
        assert_eq!(ContextToken::new(text).unwrap().as_str(), text);
    }
}

#[test]
fn invalid_context_tokens_are_rejected() {
    let too_long = "a".repeat(65);
    for text in ["", "Node", "node id", "node/id", "node..id", too_long.as_str()] {
        assert_eq!(
            ContextToken::new(text),
            Err(ProtocolError::InvalidContextToken),
            "accepted {text:?}"
        );
    }
}

#[test]
fn context_tokens_are_validated_on_decode() {
    let mut bytes = Vec::new();
    ciborium::into_writer("Provider said: token sk-live", &mut bytes).unwrap();
    assert!(ciborium::from_reader::<ContextToken, _>(bytes.as_slice()).is_err());
}

#[test]
fn empty_context_has_every_field_absent() {
    let context = ErrorContext::new();
    assert!(context.account_id.is_none());
    assert!(context.node_id.is_none());
    assert!(context.vault_id.is_none());
    assert!(context.request_id.is_none());
    assert!(context.field.is_none());
    assert!(context.retry_after_ms.is_none());
    assert!(context.count.is_none());
}

#[test]
fn context_round_trips_with_every_safe_field() {
    let context = ErrorContext::new()
        .with_account_id(account_id())
        .with_node_id(node_id())
        .with_vault_id(vault_id())
        .with_request_id(request_id())
        .with_field(ContextToken::new("node_id").unwrap())
        .with_retry_after_ms(9000)
        .with_count(3);
    let restored: ErrorContext = decoded(&context);
    assert_eq!(restored, context);
    assert!(!format!("{context:?}").contains("sk-live"));
}

#[test]
fn error_dto_round_trips() {
    let dto = ErrorDto::new(
        ErrorCode::new("storage.upload.checksum_mismatch").unwrap(),
        ErrorKind::Integrity,
        ErrorContext::new().with_node_id(node_id()),
    );
    round_trip(&dto);
    let restored: ErrorDto = decoded(&dto);
    assert_eq!(restored, dto);
}

#[test]
fn every_protocol_error_maps_to_its_fixed_code_and_kind() {
    let cases = [
        (ProtocolError::InvalidErrorCode, "protocol.error_code.invalid", ErrorKind::Bug),
        (ProtocolError::InvalidContextToken, "protocol.context_token.invalid", ErrorKind::Bug),
        (
            ProtocolError::InvalidProgressRate,
            "protocol.progress_rate.invalid",
            ErrorKind::UserActionRequired,
        ),
        (ProtocolError::CommandBusFull, "protocol.bus.command.full", ErrorKind::Transient),
        (ProtocolError::CommandBusClosed, "protocol.bus.command.closed", ErrorKind::Bug),
        (ProtocolError::QueryBusFull, "protocol.bus.query.full", ErrorKind::Transient),
        (ProtocolError::QueryBusClosed, "protocol.bus.query.closed", ErrorKind::Bug),
        (ProtocolError::QueryReplyClosed, "protocol.bus.query.reply_closed", ErrorKind::Transient),
        (ProtocolError::QueryStreamClosed, "protocol.bus.query.stream_closed", ErrorKind::Bug),
        (ProtocolError::RequestStreamClosed, "protocol.bus.request_stream.closed", ErrorKind::Bug),
        (ProtocolError::EventStreamClosed, "protocol.bus.event_stream.closed", ErrorKind::Bug),
        (
            ProtocolError::EventStreamOverflowed { skipped: 9 },
            "protocol.bus.event_stream.overflowed",
            ErrorKind::Transient,
        ),
    ];
    for (error, code, kind) in cases {
        assert_eq!(error.code(), code);
        assert_eq!(error.kind(), kind);
        assert_eq!(error.to_string(), code);
        let dto = ErrorDto::from_protocol_error(error);
        assert_eq!(dto.code.as_str(), code);
        assert_eq!(dto.kind, kind);
    }
}

#[test]
fn overflow_carries_the_skipped_count_in_safe_context() {
    let dto = ErrorDto::from_protocol_error(ProtocolError::EventStreamOverflowed { skipped: 12 });
    assert_eq!(dto.context.count, Some(12));
}

#[test]
fn protocol_errors_are_copy_and_comparable() {
    let error = ProtocolError::CommandBusFull;
    let copy = error;
    assert_eq!(error, copy);
}
