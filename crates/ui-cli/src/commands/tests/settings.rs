use crate::backend;
use crate::commands::local::build_core_local;
use protocol::{
    Command, CommandEnvelope, CommandResult, Query, QueryResult, RequestEvent, SecretString,
};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use types::RequestId;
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
fn settings_storage_recovery() {
    let data_dir = next_test_dir();
    let core = build_local_core(data_dir.clone());
    connect_and_unlock(&core, "test-password-123");

    let handle = core.query(Query::GetSettings).expect("get settings query");
    let result = wait_for_query_result(&handle, Duration::from_secs(10)).expect("query reply");
    let initial_mode = match result {
        QueryResult::Settings(settings) => settings.encryption_default,
        _ => panic!("expected Settings result, got {result:?}"),
    };

    let next = match initial_mode {
        types::EncryptionMode::Encrypted => types::EncryptionMode::Plain,
        types::EncryptionMode::Plain => types::EncryptionMode::Encrypted,
    };
    let handle =
        backend::submit_set_encryption_default(&core.core, next).expect("set encryption submit");
    let event =
        wait_for_command_terminal(&handle, Duration::from_secs(5)).expect("set encryption event");
    assert!(
        matches!(event, RequestEvent::Completed(CommandResult::EncryptionDefaultSet { mode }) if mode == next),
        "set encryption failed: {event:?}"
    );

    let handle = core.query(Query::GetSettings).expect("get settings query");
    let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
    match result {
        QueryResult::Settings(settings) => {
            assert_eq!(settings.encryption_default, next);
        }
        _ => panic!("expected Settings result, got {result:?}"),
    }

    let handle = core.query(Query::GetStorageStats).expect("storage stats query");
    let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
    match result {
        QueryResult::StorageStats(stats) => {
            assert!(stats.total_capacity_bytes > 0);
            assert!(stats.available_bytes <= stats.total_capacity_bytes);
        }
        _ => panic!("expected StorageStats result, got {result:?}"),
    }

    let handle = core.query(Query::GetRecoveryStatus).expect("recovery query");
    let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
    match result {
        QueryResult::RecoveryStatus(status) => {
            assert!(status.copies_total > 0);
        }
        _ => panic!("expected RecoveryStatus result, got {result:?}"),
    }
}

#[test]
fn operations_and_cancel() {
    let data_dir = next_test_dir();
    let core = build_local_core(data_dir.clone());
    connect_and_unlock(&core, "test-password-123");

    let handle = core.query(Query::GetOperations).expect("operations query");
    let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
    match result {
        QueryResult::Operations(list) => {
            let _ = list.operations;
        }
        _ => panic!("expected Operations result, got {result:?}"),
    }

    let fake_id = types::RequestId::from_uuid(Uuid::nil());
    let handle = backend::submit_cancel_operation(&core.core, fake_id).expect("cancel submit");
    let event = wait_for_command_terminal(&handle, Duration::from_secs(5)).expect("cancel event");
    assert!(
        matches!(event, RequestEvent::Completed(_) | RequestEvent::Failed(_)),
        "unexpected cancel event: {event:?}"
    );
}
