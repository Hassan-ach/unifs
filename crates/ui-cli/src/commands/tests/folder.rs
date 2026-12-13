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

fn wait_for_query_result(handle: &protocol::QueryHandle, timeout: Duration) -> Option<QueryResult> {
    let start = std::time::Instant::now();
    while start.elapsed() < timeout {
        match handle.try_receive() {
            Ok(Some(protocol::QueryReply::Ok(result))) => return Some(result),
            Ok(Some(protocol::QueryReply::Failed(_))) => return None,
            Ok(None) => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => return None,
        }
    }
    None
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
    fn query(&self, query: Query) -> Result<protocol::QueryHandle, protocol::ProtocolError> {
        self.core.query(query)
    }
    fn submit(
        &self,
        envelope: CommandEnvelope,
    ) -> Result<protocol::CommandHandle, protocol::ProtocolError> {
        self.core.submit(envelope)
    }
}

fn build_local_core(data_dir: std::path::PathBuf) -> TestCore {
    let _ = std::fs::remove_dir_all(&data_dir);
    let app = build_core_local(data_dir).expect("failed to build local core");
    let core = app.handle();
    TestCore { _app: app, core }
}

#[test]
fn list_root_folder_after_unlock() {
    let data_dir = next_test_dir();
    let core = build_local_core(data_dir.clone());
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
    let core = build_local_core(data_dir.clone());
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
