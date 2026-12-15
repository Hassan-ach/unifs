use std::time::Duration;

use protocol::{CommandResult, Query, QueryResult, RequestEvent};
use types::NodeId;
use uuid::Uuid;

use crate::backend;

use super::harness::{
    build_daemon_core, connect_and_unlock, next_test_dir, wait_for_command_terminal,
    wait_for_query_result,
};

#[test]
fn list_root_folder_after_unlock() {
    let data_dir = next_test_dir();
    let core = build_daemon_core(data_dir.clone());
    connect_and_unlock(&core, "test-password-123");

    let root_id = NodeId::from_uuid(Uuid::nil());
    let handle = core.query(Query::ListFolder { parent_id: root_id }).expect("list folder query");
    let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
    match result {
        QueryResult::FolderListing(listing) => {
            assert_eq!(listing.parent_id, root_id);
        }
        _ => panic!("expected FolderListing result, got {result:?}"),
    }
}

#[test]
fn create_and_list_folder() {
    let data_dir = next_test_dir();
    let core = build_daemon_core(data_dir.clone());
    connect_and_unlock(&core, "test-password-123");

    let root_id = NodeId::from_uuid(Uuid::nil());
    let handle = backend::submit_create_folder(&core.core, root_id, "TestFolder".to_owned())
        .expect("create folder submit");
    let event =
        wait_for_command_terminal(&handle, Duration::from_secs(5)).expect("create folder event");
    assert!(
        matches!(event, RequestEvent::Completed(CommandResult::FolderCreated { .. })),
        "create folder failed: {event:?}"
    );

    let handle = core.query(Query::ListFolder { parent_id: root_id }).expect("list folder query");
    let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
    match result {
        QueryResult::FolderListing(listing) => {
            assert!(
                listing.entries.iter().any(|e| e.name == "TestFolder"),
                "expected TestFolder in listing, got {:?}",
                listing.entries
            );
        }
        _ => panic!("expected FolderListing result, got {result:?}"),
    }
}
