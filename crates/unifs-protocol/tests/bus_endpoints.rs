#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use async_broadcast::{broadcast, Sender as EventSender};
use async_channel::{bounded, Receiver};
use unifs_protocol::{
    Command, CommandEnvelope, CommandRequest, CoreHandle, GlobalEvent, Progress, ProgressUnit,
    ProtocolError, Query, QueryEnvelope, QueryReply, QueryResult, RequestEvent, SettingsSnapshot,
    VaultUnlockedEvent,
};
use unifs_types::{EncryptionMode, NodeId, RequestId, VaultId};

fn request(raw: &str) -> RequestId {
    RequestId::parse_str(raw).unwrap()
}

fn node() -> NodeId {
    NodeId::parse_str("22222222-2222-4222-8222-222222222222").unwrap()
}

fn envelope(raw: &str) -> CommandEnvelope {
    CommandEnvelope::new(request(raw), Command::Delete { node_id: node() })
}

fn settings() -> QueryResult {
    QueryResult::Settings(SettingsSnapshot {
        encryption_default: EncryptionMode::Plain,
        password_at_launch: false,
    })
}

struct Fixture {
    core: CoreHandle,
    commands: Receiver<CommandRequest>,
    queries: Receiver<QueryEnvelope>,
    events: EventSender<GlobalEvent>,
}

fn fixture(command_capacity: usize, query_capacity: usize, event_capacity: usize) -> Fixture {
    let (command_tx, commands) = bounded(command_capacity);
    let (query_tx, queries) = bounded(query_capacity);
    let (events, event_rx) = broadcast(event_capacity);
    let core = CoreHandle::new(command_tx, query_tx, event_rx);
    Fixture { core, commands, queries, events }
}

#[test]
fn handle_reports_the_frozen_protocol_version() {
    let fixture = fixture(1, 1, 1);
    assert_eq!(fixture.core.protocol_version(), unifs_protocol::PROTOCOL_VERSION);
}

#[test]
fn submit_delivers_the_envelope_and_returns_a_live_stream() {
    let fixture = fixture(1, 1, 4);
    let handle = fixture.core.submit(envelope("44444444-4444-4444-8444-444444444444")).unwrap();
    assert_eq!(handle.request_id(), request("44444444-4444-4444-8444-444444444444"));

    let command_request = fixture.commands.try_recv().unwrap();
    assert_eq!(command_request.envelope().request_id(), handle.request_id());
    assert!(!command_request.events().is_closed());
    assert!(!handle.event_receiver().is_closed());
    let (_, events) = command_request.into_parts();

    events.send(RequestEvent::Accepted).unwrap();
    events
        .send(RequestEvent::Progress(Progress {
            completed: 5,
            total: Some(10),
            unit: ProgressUnit::Bytes,
        }))
        .unwrap();
    events
        .send(RequestEvent::Completed(unifs_protocol::CommandResult::Deleted { node_id: node() }))
        .unwrap();
    drop(events);

    assert!(matches!(handle.try_next_event().unwrap(), Some(RequestEvent::Accepted)));
    assert!(matches!(handle.try_next_event().unwrap(), Some(RequestEvent::Progress(_))));
    assert!(matches!(handle.try_next_event().unwrap(), Some(RequestEvent::Completed(_))));
    assert_eq!(handle.try_next_event().err(), Some(ProtocolError::RequestStreamClosed));
}

#[test]
fn submit_reports_a_full_command_endpoint() {
    let fixture = fixture(1, 1, 1);
    fixture.core.submit(envelope("44444444-4444-4444-8444-444444444444")).unwrap();
    let second = fixture.core.submit(envelope("55555555-5555-4555-8555-555555555555"));
    assert_eq!(second.err(), Some(ProtocolError::CommandBusFull));
}

#[test]
fn submit_reports_a_closed_command_endpoint() {
    let fixture = fixture(1, 1, 1);
    drop(fixture.commands);
    let result = fixture.core.submit(envelope("44444444-4444-4444-8444-444444444444"));
    assert_eq!(result.err(), Some(ProtocolError::CommandBusClosed));
}

#[test]
fn query_delivers_one_reply_and_then_closes() {
    let fixture = fixture(1, 1, 1);
    let handle = fixture.core.query(Query::GetSettings).unwrap();
    assert!(!handle.reply_receiver().is_closed());
    let query_envelope = fixture.queries.try_recv().unwrap();
    let (query, reply) = query_envelope.into_parts();
    assert!(matches!(query, Query::GetSettings));
    reply.reply(settings()).unwrap();

    assert_eq!(handle.try_receive().unwrap(), Some(QueryReply::Ok(settings())));
    assert_eq!(handle.try_receive().err(), Some(ProtocolError::QueryStreamClosed));
}

#[test]
fn query_failure_is_the_single_reply() {
    let fixture = fixture(1, 1, 1);
    let handle = fixture.core.query(Query::GetFile { file_id: node() }).unwrap();
    let (_, reply) = fixture.queries.try_recv().unwrap().into_parts();
    let error = unifs_protocol::ErrorDto::from_protocol_error(ProtocolError::CommandBusFull);
    reply.fail(error.clone()).unwrap();
    assert_eq!(handle.try_receive().unwrap(), Some(QueryReply::Failed(error)));
    assert_eq!(handle.try_receive().err(), Some(ProtocolError::QueryStreamClosed));
}

#[test]
fn query_reports_a_full_query_endpoint() {
    let fixture = fixture(1, 1, 1);
    fixture.core.query(Query::GetSettings).unwrap();
    let second = fixture.core.query(Query::GetSettings);
    assert_eq!(second.err(), Some(ProtocolError::QueryBusFull));
}

#[test]
fn query_reports_a_closed_query_endpoint() {
    let fixture = fixture(1, 1, 1);
    drop(fixture.queries);
    let result = fixture.core.query(Query::GetSettings);
    assert_eq!(result.err(), Some(ProtocolError::QueryBusClosed));
}

#[test]
fn global_events_reach_the_handle_and_every_other_receiver() {
    let fixture = fixture(1, 1, 4);
    let mut other = fixture.events.new_receiver();
    let expected = GlobalEvent::VaultUnlocked(VaultUnlockedEvent {
        vault_id: VaultId::parse_str("33333333-3333-4333-8333-333333333333").unwrap(),
    });
    fixture.events.try_broadcast(expected.clone()).unwrap();
    let mut core = fixture.core.clone();
    assert_eq!(core.try_next_event().unwrap(), Some(expected.clone()));
    assert_eq!(other.try_recv().unwrap(), expected);
}

#[test]
fn global_event_stream_reports_empty_and_closed() {
    let mut fixture = fixture(1, 1, 1);
    assert_eq!(fixture.core.try_next_event().unwrap(), None);
    drop(fixture.events);
    assert_eq!(fixture.core.try_next_event().err(), Some(ProtocolError::EventStreamClosed));
}

#[test]
fn global_event_overflow_reports_the_skipped_count() {
    let mut fixture = fixture(1, 1, 1);
    fixture.events.set_overflow(true);
    fixture.events.try_broadcast(GlobalEvent::VaultLocked).unwrap();
    fixture.events.try_broadcast(GlobalEvent::VaultLocked).unwrap();
    fixture.events.try_broadcast(GlobalEvent::VaultLocked).unwrap();
    match fixture.core.try_next_event() {
        Err(ProtocolError::EventStreamOverflowed { skipped }) => assert!(skipped >= 1),
        other => panic!("unexpected event poll {other:?}"),
    }
}

#[test]
fn sender_and_receiver_accessors_expose_the_live_endpoints() {
    let mut fixture = fixture(1, 1, 1);
    assert!(!fixture.core.command_sender().is_closed());
    assert!(!fixture.core.query_sender().is_closed());
    fixture.events.try_broadcast(GlobalEvent::VaultLocked).unwrap();
    assert!(matches!(fixture.core.event_receiver().try_recv(), Ok(GlobalEvent::VaultLocked)));

    let (command_tx, _command_rx) = bounded(1);
    let (query_tx, _query_rx) = bounded(1);
    let (event_tx, event_rx) = broadcast(1);
    let core = CoreHandle::new(command_tx, query_tx, event_rx);
    let (commands, queries, mut events) = core.into_parts();
    assert!(!commands.is_closed());
    assert!(!queries.is_closed());
    assert!(events.try_recv().is_err());
    drop(event_tx);
}

#[test]
fn request_event_sender_reports_a_closed_handle() {
    let fixture = fixture(1, 1, 1);
    let handle = fixture.core.submit(envelope("44444444-4444-4444-8444-444444444444")).unwrap();
    let command_request = fixture.commands.try_recv().unwrap();
    let (_, events) = command_request.into_parts();
    assert!(!events.is_closed());
    drop(handle);
    assert!(events.is_closed());
    assert_eq!(events.send(RequestEvent::Accepted), Err(ProtocolError::RequestStreamClosed));
}

#[test]
fn query_reply_sender_reports_a_closed_handle() {
    let fixture = fixture(1, 1, 1);
    let handle = fixture.core.query(Query::GetSettings).unwrap();
    let (query, reply) = fixture.queries.try_recv().unwrap().into_parts();
    assert!(matches!(query, Query::GetSettings));
    assert!(!reply.is_closed());
    drop(handle);
    assert!(reply.is_closed());
    assert_eq!(reply.reply(settings()), Err(ProtocolError::QueryReplyClosed));
}
