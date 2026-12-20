use std::time::{Duration, Instant};

use protocol::{CommandHandle, CommandResult, Query, QueryResult, RequestEvent};
use types::{NodeId, RequestId};
use uuid::Uuid;

use crate::backend;
use crate::commands::runner;

use super::harness::{build_daemon_core, connect_and_unlock, next_test_dir, wait_for_query_result};

#[test]
fn detached_submission_returns_before_the_command_finishes_and_the_daemon_keeps_running() {
    let core = build_daemon_core(next_test_dir());
    connect_and_unlock(&core, "test-password-123");
    let root_id = NodeId::from_uuid(Uuid::nil());

    let handle = backend::submit_create_folder(&core.core, root_id, "Detached".to_owned())
        .expect("create folder submit");
    let started = Instant::now();
    let event = runner::finish(&core.core, handle, true, "create folder").expect("detached finish");
    assert!(event.is_none(), "detached mode must not wait for a terminal event");
    assert!(started.elapsed() < Duration::from_secs(1), "detached mode must return promptly");

    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let handle =
            core.query(Query::ListFolder { parent_id: root_id }).expect("list folder query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        if let QueryResult::FolderListing(listing) = result {
            if listing.entries.iter().any(|entry| entry.name == "Detached") {
                break;
            }
        }
        assert!(Instant::now() < deadline, "the daemon did not create the detached folder");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn attached_submission_returns_the_terminal_event() {
    let core = build_daemon_core(next_test_dir());
    connect_and_unlock(&core, "test-password-123");
    let root_id = NodeId::from_uuid(Uuid::nil());

    let handle = backend::submit_create_folder(&core.core, root_id, "Attached".to_owned())
        .expect("create folder submit");
    let event =
        runner::finish(&core.core, handle, false, "create folder").expect("attached finish");
    assert!(
        matches!(event, Some(RequestEvent::Completed(CommandResult::FolderCreated { .. }))),
        "unexpected event: {event:?}"
    );
}

#[test]
fn connection_loss_reports_the_request_id_and_the_cancel_hint() {
    let core = build_daemon_core(next_test_dir());
    let request_id = RequestId::from_uuid(Uuid::new_v4());
    let (sender, receiver) = async_channel::unbounded::<RequestEvent>();
    drop(sender);
    let handle = CommandHandle::from_receiver(request_id, receiver);

    let error =
        runner::finish(&core.core, handle, false, "delete").expect_err("closed event stream");

    assert!(error.contains(&request_id.to_string()), "missing request id: {error}");
    assert!(error.contains("may still be running in the daemon"), "missing running hint: {error}");
    assert!(error.contains("unifs-cli operation list"), "missing list hint: {error}");
    assert!(
        error.contains(&format!("unifs-cli operation cancel {request_id}")),
        "missing cancel hint: {error}"
    );
}
