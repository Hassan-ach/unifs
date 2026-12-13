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

fn create_mock_file(path: &std::path::Path, size_bytes: u64) -> Vec<u8> {
    let mut data = Vec::with_capacity(size_bytes as usize);
    let mut seed: u64 = 0x1234_5678_9abc_def0;
    for i in 0..size_bytes {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        data.push(((seed >> 32) ^ i) as u8);
    }
    std::fs::write(path, &data).expect("write mock file");
    data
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
fn upload_and_download() {
    let data_dir = next_test_dir();
    let core = build_local_core(data_dir.clone());
    connect_and_unlock(&core, "test-password-123");

    let file1 = data_dir.join("mock_file1.bin");
    let file2 = data_dir.join("mock_file2.txt");
    create_mock_file(&file1, 1024);
    create_mock_file(&file2, 512);

    let root_id = NodeId::from_uuid(Uuid::nil());
    let handle = backend::submit_upload_files(&core.core, root_id, vec![file1, file2])
        .expect("upload submit");
    let event = wait_for_command_terminal(&handle, Duration::from_secs(10)).expect("upload event");
    assert!(
        matches!(event, RequestEvent::Completed(CommandResult::UploadCompleted { .. })),
        "upload failed: {event:?}"
    );

    let handle = core.query(Query::ListFolder { parent_id: root_id }).expect("list folder query");
    let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
    let file_ids: Vec<NodeId> = match result {
        QueryResult::FolderListing(listing) => listing
            .entries
            .iter()
            .filter(|e| e.kind == types::NodeKind::File)
            .map(|e| e.node_id)
            .collect(),
        _ => panic!("expected FolderListing result, got {result:?}"),
    };
    assert!(!file_ids.is_empty(), "expected uploaded files in listing");

    let dest = data_dir.join("downloaded_file.bin");
    let Some(file_id) = file_ids.first().copied() else {
        panic!("expected at least one uploaded file");
    };
    let handle =
        backend::submit_download_file(&core.core, file_id, dest.clone()).expect("download submit");
    let event =
        wait_for_command_terminal(&handle, Duration::from_secs(10)).expect("download event");
    assert!(
        matches!(event, RequestEvent::Completed(CommandResult::DownloadCompleted { .. })),
        "download failed: {event:?}"
    );
    assert!(dest.exists(), "downloaded file should exist at {dest:?}");
}

#[test]
fn file_details_and_search() {
    let data_dir = next_test_dir();
    let core = build_local_core(data_dir.clone());
    connect_and_unlock(&core, "test-password-123");

    let file_path = data_dir.join("search_target.bin");
    create_mock_file(&file_path, 256);
    let root_id = NodeId::from_uuid(Uuid::nil());
    let handle =
        backend::submit_upload_files(&core.core, root_id, vec![file_path]).expect("upload submit");
    wait_for_command_terminal(&handle, Duration::from_secs(10)).expect("upload event");

    let handle = core.query(Query::ListFolder { parent_id: root_id }).expect("list folder query");
    let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
    let file_id = match result {
        QueryResult::FolderListing(listing) => listing
            .entries
            .iter()
            .find(|e| e.kind == types::NodeKind::File)
            .map(|e| e.node_id)
            .expect("no file found"),
        _ => panic!("expected FolderListing result, got {result:?}"),
    };

    let handle = core.query(Query::GetFile { file_id }).expect("get file query");
    let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
    match result {
        QueryResult::File(detail) => {
            assert_eq!(detail.node.node_id, file_id);
            assert!(detail.node.size_bytes.is_some());
        }
        _ => panic!("expected File result, got {result:?}"),
    }

    let handle = core
        .query(Query::Search { text: "search_target".to_owned(), limit: None })
        .expect("search query");
    let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
    match result {
        QueryResult::SearchResults(results) => {
            assert!(!results.matches.is_empty(), "expected search results, got empty");
        }
        _ => panic!("expected SearchResults result, got {result:?}"),
    }
}
