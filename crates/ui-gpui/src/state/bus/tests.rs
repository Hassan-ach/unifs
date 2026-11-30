use std::sync::Arc;

use async_broadcast::broadcast;
use async_channel::{bounded, unbounded};
use protocol::{
    CommandRequest, ErrorDto, GlobalEvent, QueryReply, QueryResult, RequestEvent,
    RequestEventSender, SessionStateReport,
};
use types::{NodeId, RequestId};

use super::*;
use crate::error::Error as UiError;
use crate::ports::Clock;
use crate::testing::{FakeClock, FakeCore, FakeDialogs, FakeIdentifiers};

fn request_id(index: u8) -> RequestId {
    RequestId::parse_str(&format!("00000000-0000-4000-8000-0000000000{index:02}")).expect("id")
}

fn root_id() -> NodeId {
    NodeId::parse_str("00000000-0000-0000-0000-000000000000").expect("root")
}

#[test]
fn a_submission_uses_the_injected_identifier_and_reaches_the_core() {
    let core = FakeCore::new();
    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(protocol::CommandResult::FolderCreated {
            folder: protocol::NodeSummary {
                node_id: root_id(),
                parent_id: Some(root_id()),
                kind: types::NodeKind::Folder,
                name: "Docs".to_owned(),
                size_bytes: None,
                stored_size_bytes: None,
                encryption_mode: None,
                status: types::NodeStatus::Complete,
                part_count: 0,
                has_thumbnail: false,
            },
        }),
    ]);
    let identifiers = Arc::new(FakeIdentifiers::with(vec![request_id(1)]));
    let bus = Bus::new(core.handle(), Arc::clone(&identifiers) as Arc<dyn IdentifierSource>);
    let submission = bus
        .submit(Command::CreateFolder { parent_id: root_id(), name: "Docs".to_owned() })
        .expect("submit");
    assert_eq!(submission.request_id, request_id(1));
    core.pump();
    let queued = core.commands();
    assert_eq!(queued.len(), 1);
    assert_eq!(queued.first().map(|entry| entry.0), Some(request_id(1)));
    assert_eq!(
        queued.first().map(|entry| entry.1.kind()),
        Some(protocol::CommandKind::CreateFolder)
    );
}

#[test]
fn a_query_reply_arrives_through_the_real_endpoint() {
    let core = FakeCore::new();
    core.script_query(QueryReply::Ok(QueryResult::SessionState(SessionStateReport {
        state: protocol::SessionState::Unlocked,
    })));
    let identifiers = Arc::new(FakeIdentifiers::with(vec![]));
    let bus = Bus::new(core.handle(), identifiers as Arc<dyn IdentifierSource>);
    let handle = bus.query(Query::GetSessionState).expect("query");
    core.pump();
    let reply = handle.reply_receiver().recv_blocking().expect("reply");
    match reply {
        QueryReply::Ok(QueryResult::SessionState(report)) => {
            assert_eq!(report.state, protocol::SessionState::Unlocked)
        }
        other => panic!("unexpected reply {other:?}"),
    }
    assert_eq!(core.queries(), vec![Query::GetSessionState]);
}

#[test]
fn an_exhausted_identifier_source_is_a_ui_failure() {
    let core = FakeCore::new();
    let identifiers = Arc::new(FakeIdentifiers::exhausted());
    let bus = Bus::new(core.handle(), identifiers as Arc<dyn IdentifierSource>);
    let failure = bus
        .submit(Command::CreateFolder { parent_id: root_id(), name: "Docs".to_owned() })
        .expect_err("identifier failure");
    assert_eq!(failure, Failure::Ui(UiError::IdentifiersExhausted));
}

#[test]
fn a_full_command_endpoint_surfaces_the_protocol_error() {
    let (commands, _receiver) = bounded(1);
    let (queries, _query_receiver) = bounded(1);
    let (_events, event_receiver) = broadcast(2);
    let (event_sender, _event_handle) = unbounded();
    let filler = CommandRequest::new(
        CommandEnvelope::new(request_id(9), Command::ConfirmRecoveryKeysSaved),
        RequestEventSender::new(event_sender),
    );
    commands.try_send(filler).expect("fill the command endpoint");
    let handle = CoreHandle::new(commands, queries, event_receiver);
    let identifiers = Arc::new(FakeIdentifiers::with(vec![request_id(3)]));
    let bus = Bus::new(handle, identifiers as Arc<dyn IdentifierSource>);
    let failure = bus
        .submit(Command::CreateFolder { parent_id: root_id(), name: "Docs".to_owned() })
        .expect_err("full bus");
    match failure {
        Failure::Bus(error) => {
            assert_eq!(error.code.as_str(), "protocol.bus.command.full")
        }
        other => panic!("unexpected failure {other:?}"),
    }
}

#[test]
fn global_events_arrive_through_a_subscription() {
    let core = FakeCore::new();
    let mut handle = core.handle();
    let mut events = handle.event_receiver().clone();
    core.send_event(GlobalEvent::VaultLocked);
    let event = events.recv_blocking().expect("event");
    assert_eq!(event, GlobalEvent::VaultLocked);
}

#[test]
fn port_failures_and_bus_failures_have_distinct_messages() {
    let dto = ErrorDto::from_protocol_error(ProtocolError::CommandBusFull);
    let bus = Failure::Bus(Box::new(dto));
    let ui = Failure::Ui(UiError::DialogsFailed);
    assert_ne!(bus.message(), ui.message());
    assert_eq!(bus.source_label(), "bus");
    assert_eq!(ui.source_label(), "ui");
}

#[test]
fn fake_ports_are_usable_and_bounded() {
    let clock = FakeClock::new(1_000);
    let before = clock.now().expect("time");
    clock.advance(250);
    let after = clock.now().expect("time");
    assert_eq!(after.unix_ms - before.unix_ms, 250);

    let dialogs = FakeDialogs::new();
    dialogs.set_pick_files(Some(vec!["/in/a.txt".into()]));
    assert!(dialogs.take_pick_files().expect("pick").is_some());
    dialogs.fail_next();
    assert!(dialogs.take_pick_files().is_err());
}
