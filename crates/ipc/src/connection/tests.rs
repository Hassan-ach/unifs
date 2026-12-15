use super::*;
use std::collections::HashSet;
use std::sync::Arc;

use tokio::sync::Mutex;

use crate::error::IpcdError;

#[test]
fn constant_time_eq_returns_true_for_equal_strings() {
    assert!(constant_time_eq("hello", "hello"));
    assert!(constant_time_eq("", ""));
    assert!(constant_time_eq("a", "a"));
}

#[test]
fn constant_time_eq_returns_false_for_different_strings() {
    assert!(!constant_time_eq("hello", "world"));
    assert!(!constant_time_eq("abc", "abd"));
}

#[test]
fn constant_time_eq_returns_false_for_different_lengths() {
    assert!(!constant_time_eq("hello", "helloo"));
    assert!(!constant_time_eq("", "a"));
    assert!(!constant_time_eq("a", ""));
}

#[test]
fn protocol_error_client_messages_match_variants() {
    assert_eq!(
        IpcdError::Protocol("command bus full".to_owned()).client_message(),
        "command bus full"
    );
    assert_eq!(IpcdError::Protocol("query bus full".to_owned()).client_message(), "query bus full");
    assert_eq!(
        IpcdError::Protocol("invalid progress rate".to_owned()).client_message(),
        "invalid progress rate"
    );
    assert_eq!(
        IpcdError::Serialization(serde_json::from_str::<serde_json::Value>("{bad").unwrap_err())
            .client_message(),
        "invalid message format"
    );
    assert_eq!(IpcdError::ChannelClosed.client_message(), "service channel closed");
    assert_eq!(IpcdError::InvalidMessage.client_message(), "invalid message format");
}

#[tokio::test]
async fn connection_guard_removes_id_on_drop() {
    let id = uuid::Uuid::new_v4();
    let active = Arc::new(Mutex::new(HashSet::new()));
    active.lock().await.insert(id);

    {
        let _guard = ConnectionGuard { active_connections: Arc::clone(&active), connection_id: id };
        assert!(active.lock().await.contains(&id));
    }

    assert!(!active.lock().await.contains(&id));
}

#[test]
fn protocol_error_to_client_message_covers_all_variants() {
    use protocol::ProtocolError;

    assert_eq!(
        protocol_error_to_client_message(&ProtocolError::InvalidErrorCode),
        "invalid error code"
    );
    assert_eq!(
        protocol_error_to_client_message(&ProtocolError::InvalidContextToken),
        "invalid context token"
    );
    assert_eq!(
        protocol_error_to_client_message(&ProtocolError::InvalidProgressRate),
        "invalid progress rate"
    );
    assert_eq!(
        protocol_error_to_client_message(&ProtocolError::CommandBusFull),
        "command bus full"
    );
    assert_eq!(
        protocol_error_to_client_message(&ProtocolError::CommandBusClosed),
        "command bus closed"
    );
    assert_eq!(protocol_error_to_client_message(&ProtocolError::QueryBusFull), "query bus full");
    assert_eq!(
        protocol_error_to_client_message(&ProtocolError::QueryBusClosed),
        "query bus closed"
    );
    assert_eq!(
        protocol_error_to_client_message(&ProtocolError::QueryReplyClosed),
        "query reply closed"
    );
    assert_eq!(
        protocol_error_to_client_message(&ProtocolError::QueryStreamClosed),
        "query stream closed"
    );
    assert_eq!(
        protocol_error_to_client_message(&ProtocolError::RequestStreamClosed),
        "request stream closed"
    );
    assert_eq!(
        protocol_error_to_client_message(&ProtocolError::EventStreamClosed),
        "event stream closed"
    );
    assert_eq!(
        protocol_error_to_client_message(&ProtocolError::EventStreamOverflowed { skipped: 3 }),
        "event stream overflowed, 3 events skipped"
    );
}
