#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::round_trip;
use proptest::prelude::*;
use unifs_protocol::{classify_submission, Command, CommandEnvelope, IdempotencyKey, ReplayState};
use unifs_types::{NodeId, RequestId};

fn node() -> NodeId {
    NodeId::parse_str("22222222-2222-4222-8222-222222222222").unwrap()
}

fn request(raw: &str) -> RequestId {
    RequestId::parse_str(raw).unwrap()
}

fn envelope(raw: &str, command: Command) -> CommandEnvelope {
    CommandEnvelope::new(request(raw), command)
}

fn delete() -> Command {
    Command::Delete { node_id: node() }
}

fn cancel() -> Command {
    Command::CancelOperation { target_request_id: request("44444444-4444-4444-8444-444444444444") }
}

#[test]
fn idempotency_key_wraps_exactly_the_request_identifier() {
    let envelope = envelope("44444444-4444-4444-8444-444444444444", delete());
    let key: IdempotencyKey = envelope.idempotency_key();
    assert_eq!(key.request_id(), envelope.request_id());
}

#[test]
fn idempotency_key_round_trips_transparently() {
    let key = envelope("44444444-4444-4444-8444-444444444444", delete()).idempotency_key();
    round_trip(&key);
}

#[test]
fn the_same_identifier_is_a_replay_even_when_the_command_differs() {
    let first = envelope("44444444-4444-4444-8444-444444444444", delete());
    let replay = envelope("44444444-4444-4444-8444-444444444444", cancel());
    assert_eq!(classify_submission(&first, &replay), ReplayState::Replay);
}

#[test]
fn a_different_identifier_is_a_first_submission_even_for_an_identical_command() {
    let first = envelope("44444444-4444-4444-8444-444444444444", delete());
    let other = envelope("55555555-5555-4555-8555-555555555555", delete());
    assert_eq!(classify_submission(&first, &other), ReplayState::FirstSubmission);
}

#[test]
fn classification_is_symmetric_on_identity() {
    let first = envelope("44444444-4444-4444-8444-444444444444", delete());
    let other = envelope("55555555-5555-4555-8555-555555555555", delete());
    assert_eq!(classify_submission(&first, &other), ReplayState::FirstSubmission);
    assert_eq!(classify_submission(&other, &first), ReplayState::FirstSubmission);
    assert_eq!(classify_submission(&first, &first), ReplayState::Replay);
}

fn uuid_text(bytes: [u8; 16]) -> String {
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

proptest! {
    #[test]
    fn replay_holds_exactly_when_the_identifiers_are_equal(
        left in any::<[u8; 16]>(),
        right in any::<[u8; 16]>(),
    ) {
        let left_id = RequestId::parse_str(&uuid_text(left)).unwrap();
        let right_id = RequestId::parse_str(&uuid_text(right)).unwrap();
        let left_envelope = CommandEnvelope::new(left_id, delete());
        let right_envelope = CommandEnvelope::new(right_id, cancel());
        let expected = if left_id == right_id { ReplayState::Replay } else { ReplayState::FirstSubmission };
        prop_assert_eq!(classify_submission(&left_envelope, &right_envelope), expected);
    }
}
