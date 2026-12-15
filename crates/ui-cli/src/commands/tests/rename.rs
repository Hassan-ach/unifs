use std::time::Duration;

use protocol::{CommandResult, Query, QueryResult, RequestEvent};
use types::NodeId;
use uuid::Uuid;

use crate::backend;

use super::harness::{
    build_daemon_core, connect_and_unlock, next_test_dir, wait_for_command_terminal,
};

#[test]
fn rename_move_delete() {
    let data_dir = next_test_dir();
    let core = build_daemon_core(data_dir.clone());
    connect_and_unlock(&core, "test-password-123");

    let root_id = NodeId::from_uuid(Uuid::nil());
    let handle = backend::submit_create_folder(&core.core, root_id, "ToRename".to_owned())
        .expect("create folder submit");
    let event =
        wait_for_command_terminal(&handle, Duration::from_secs(5)).expect("create folder event");
    assert!(
        matches!(event, RequestEvent::Completed(CommandResult::FolderCreated { .. })),
        "create folder failed: {event:?}"
    );

    let handle = core.query(Query::ListFolder { parent_id: root_id }).expect("list folder query");
    let result = crate::backend::wait_for_query_result(&handle, Duration::from_secs(5))
        .expect("query reply");
    let folder_id = match result {
        QueryResult::FolderListing(listing) => listing
            .entries
            .iter()
            .find(|e| e.name == "ToRename")
            .map(|e| e.node_id)
            .expect("ToRename folder not found"),
        _ => panic!("expected FolderListing result, got {result:?}"),
    };

    let handle = backend::submit_rename(&core.core, folder_id, "RenamedFolder".to_owned())
        .expect("rename submit");
    let event = wait_for_command_terminal(&handle, Duration::from_secs(5)).expect("rename event");
    assert!(
        matches!(event, RequestEvent::Completed(CommandResult::Renamed { .. })),
        "rename failed: {event:?}"
    );

    let handle = core.query(Query::ListFolder { parent_id: root_id }).expect("list folder query");
    let result = crate::backend::wait_for_query_result(&handle, Duration::from_secs(5))
        .expect("query reply");
    match result {
        QueryResult::FolderListing(listing) => {
            assert!(
                listing.entries.iter().any(|e| e.name == "RenamedFolder"),
                "expected RenamedFolder, got {:?}",
                listing.entries
            );
            assert!(
                !listing.entries.iter().any(|e| e.name == "ToRename"),
                "ToRename should no longer exist"
            );
        }
        _ => panic!("expected FolderListing result, got {result:?}"),
    }

    let handle = backend::submit_move(&core.core, folder_id, root_id).expect("move submit");
    let event = wait_for_command_terminal(&handle, Duration::from_secs(5)).expect("move event");
    assert!(
        matches!(event, RequestEvent::Completed(CommandResult::Moved { .. })),
        "move failed: {event:?}"
    );

    let handle = backend::submit_delete(&core.core, folder_id).expect("delete submit");
    let event = wait_for_command_terminal(&handle, Duration::from_secs(5)).expect("delete event");
    assert!(
        matches!(event, RequestEvent::Completed(CommandResult::Deleted { .. })),
        "delete failed: {event:?}"
    );
}
