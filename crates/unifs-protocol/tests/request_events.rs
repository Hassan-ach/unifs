#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{decoded, round_trip};
use unifs_protocol::{
    CommandResult, ContextToken, ErrorCode, ErrorContext, ErrorDto, Progress, ProgressUnit,
    RecoveryKeySet, RequestEvent, SecretString,
};
use unifs_types::{ErrorKind, NodeId};

fn request_event_samples() -> Vec<RequestEvent> {
    vec![
        RequestEvent::Accepted,
        RequestEvent::Progress(Progress {
            completed: 10,
            total: Some(100),
            unit: ProgressUnit::Bytes,
        }),
        RequestEvent::Completed(CommandResult::Deleted {
            node_id: NodeId::parse_str("22222222-2222-4222-8222-222222222222").unwrap(),
        }),
        RequestEvent::Failed(ErrorDto::new(
            ErrorCode::new("storage.download.object_missing").unwrap(),
            ErrorKind::NotFound,
            ErrorContext::new().with_field(ContextToken::new("node_id").unwrap()),
        )),
    ]
}

#[test]
fn every_request_event_round_trips() {
    for event in request_event_samples() {
        round_trip(&event);
    }
}

#[test]
fn only_completed_and_failed_are_terminal() {
    let events = request_event_samples();
    let terminal: Vec<bool> = events.iter().map(RequestEvent::is_terminal).collect();
    assert_eq!(terminal, vec![false, false, true, true]);
}

#[test]
fn progress_payload_survives_the_round_trip() {
    let event =
        RequestEvent::Progress(Progress { completed: 42, total: None, unit: ProgressUnit::Items });
    let restored: RequestEvent = decoded(&event);
    match restored {
        RequestEvent::Progress(progress) => {
            assert_eq!(progress.completed, 42);
            assert_eq!(progress.total, None);
            assert_eq!(progress.unit, ProgressUnit::Items);
        }
        other => panic!("unexpected event {other:?}"),
    }
}

#[test]
fn completed_can_carry_secret_recovery_keys_without_printing_them() {
    let keys = RecoveryKeySet::new([
        SecretString::new("alpha-key-0001"),
        SecretString::new("bravo-key-0002"),
        SecretString::new("charlie-key-0003"),
        SecretString::new("delta-key-0004"),
        SecretString::new("echo-key-0005"),
    ]);
    let event = RequestEvent::Completed(CommandResult::RecoveryKeysRegenerated { keys });
    let rendered = format!("{event:?}");
    assert!(rendered.contains("[redacted]"));
    for value in
        ["alpha-key-0001", "bravo-key-0002", "charlie-key-0003", "delta-key-0004", "echo-key-0005"]
    {
        assert!(!rendered.contains(value));
    }
    round_trip(&event);
}

#[test]
fn request_event_encoding_uses_the_event_tag() {
    let event = RequestEvent::Accepted;
    let mut bytes = Vec::new();
    ciborium::into_writer(&event, &mut bytes).unwrap();
    let value: ciborium::Value = ciborium::from_reader(bytes.as_slice()).unwrap();
    let map = value.as_map().unwrap();
    let tag_key = ciborium::Value::Text("event".to_owned());
    let tag_value =
        map.iter().find(|(key, _)| key == &tag_key).map(|(_, value)| value.clone()).unwrap();
    assert_eq!(tag_value, ciborium::Value::Text("Accepted".to_owned()));
}
