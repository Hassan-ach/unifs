use crate::backend;
use crate::commands::local::build_core_local;
use protocol::{
    Command, CommandEnvelope, CommandResult, Query, QueryResult, RequestEvent, SecretString,
};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use types::{NodeId, RequestId};
use uuid::Uuid;

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn next_test_dir() -> std::path::PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("un-cli-test-{}", n))
}

fn wait_for_command_terminal(
    handle: &protocol::CommandHandle,
    timeout: Duration,
) -> Option<RequestEvent> {
    let start = std::time::Instant::now();
    while start.elapsed() < timeout {
        match handle.try_next_event() {
            Ok(Some(event)) => {
                if event.is_terminal() {
                    return Some(event);
                }
            }
            Ok(None) => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => return None,
        }
    }
    None
}

fn connect_and_unlock(core: &TestCore, password: &str) {
    let envelope = CommandEnvelope::new(
        RequestId::from_uuid(Uuid::new_v4()),
        Command::ConnectAccount { provider: types::ProviderId::Local, reconnect_account_id: None },
    );
    let handle = core.submit(envelope).expect("connect submit");
    wait_for_command_terminal(&handle, Duration::from_secs(10)).expect("connect event");

    let envelope = CommandEnvelope::new(
        RequestId::from_uuid(Uuid::new_v4()),
        Command::CreateVault {
            password: SecretString::new(password.to_owned()),
            encryption_default: types::EncryptionMode::Encrypted,
        },
    );
    let handle = core.submit(envelope).expect("create vault submit");
    wait_for_command_terminal(&handle, Duration::from_secs(10)).expect("create vault event");

    let envelope = CommandEnvelope::new(
        RequestId::from_uuid(Uuid::new_v4()),
        Command::UnlockVault { password: SecretString::new(password.to_owned()) },
    );
    let handle = core.submit(envelope).expect("unlock submit");
    wait_for_command_terminal(&handle, Duration::from_secs(10)).expect("unlock event");
}

struct TestCore {
    _app: app::UnifsApp,
    core: protocol::CoreHandle,
}

impl TestCore {
    fn submit(
        &self,
        envelope: CommandEnvelope,
    ) -> Result<protocol::CommandHandle, protocol::ProtocolError> {
        self.core.submit(envelope)
    }
    fn query(&self, query: Query) -> Result<protocol::QueryHandle, protocol::ProtocolError> {
        self.core.query(query)
    }
}

fn build_local_core(data_dir: std::path::PathBuf) -> TestCore {
    let _ = std::fs::remove_dir_all(&data_dir);
    let app = build_core_local(data_dir).expect("failed to build local core");
    let core = app.handle();
    TestCore { _app: app, core }
}

#[test]
fn rename_move_delete() {
    let data_dir = next_test_dir();
    let core = build_local_core(data_dir.clone());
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
