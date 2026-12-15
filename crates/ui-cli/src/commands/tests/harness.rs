use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::commands::local::build_core_local;
use ipc::{bind_listener, Client, Server};
use protocol::{
    Command, CommandEnvelope, CommandHandle, CommandResult, CoreHandle, ProtocolError, Query,
    QueryHandle, QueryReply, QueryResult, RequestEvent, SecretString,
};
use types::{ProviderId, RequestId};
use uuid::Uuid;

static DIR_COUNTER: AtomicU64 = AtomicU64::new(0);
static SOCKET_COUNTER: AtomicU64 = AtomicU64::new(0);

struct DaemonGuard {
    _runtime: tokio::runtime::Runtime,
    _server: tokio::task::JoinHandle<()>,
    _data_dir: PathBuf,
}

pub(crate) struct TestCore {
    pub(crate) core: CoreHandle,
    _guard: DaemonGuard,
}

impl TestCore {
    pub(crate) fn query(&self, query: Query) -> Result<QueryHandle, ProtocolError> {
        self.core.query(query)
    }

    pub(crate) fn submit(&self, envelope: CommandEnvelope) -> Result<CommandHandle, ProtocolError> {
        self.core.submit(envelope)
    }
}

pub(crate) fn next_test_dir() -> PathBuf {
    let n = DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("un-cli-test-{}", n))
}

pub(crate) fn build_daemon_core(data_dir: PathBuf) -> TestCore {
    let _ = std::fs::remove_dir_all(&data_dir);
    let app = build_core_local(data_dir.clone()).expect("failed to build local test app");
    let runtime =
        tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
    let (socket, server) = runtime.block_on(spawn_ipc_server(app));
    let core = runtime
        .block_on(async { Client::connect(&socket, None).await })
        .expect("ipc connect")
        .into_handle();
    TestCore {
        core,
        _guard: DaemonGuard { _runtime: runtime, _server: server, _data_dir: data_dir },
    }
}

async fn spawn_ipc_server(app: app::UnifsApp) -> (PathBuf, tokio::task::JoinHandle<()>) {
    let n = SOCKET_COUNTER.fetch_add(1, Ordering::Relaxed);
    let socket = std::env::temp_dir().join(format!("unifs-cli-{}-{n}.sock", std::process::id()));
    let listener = bind_listener(&socket).expect("bind daemon listener");
    let server = Server::new(app, listener, socket.clone(), 64, None);
    let handle = tokio::spawn(async move {
        let _ = server.run().await;
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    (socket, handle)
}

pub(crate) fn wait_for_query_result(
    handle: &QueryHandle,
    timeout: Duration,
) -> Option<QueryResult> {
    let start = std::time::Instant::now();
    while start.elapsed() < timeout {
        match handle.try_receive() {
            Ok(Some(QueryReply::Ok(result))) => return Some(result),
            Ok(Some(QueryReply::Failed(_))) => return None,
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => return None,
        }
    }
    None
}

pub(crate) fn wait_for_command_terminal(
    handle: &CommandHandle,
    timeout: Duration,
) -> Option<RequestEvent> {
    let start = std::time::Instant::now();
    while start.elapsed() < timeout {
        match handle.try_next_event() {
            Ok(Some(event)) if event.is_terminal() => return Some(event),
            Ok(Some(_)) => {}
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => return None,
        }
    }
    None
}

pub(crate) fn connect_account(core: &TestCore) {
    let envelope = CommandEnvelope::new(
        RequestId::from_uuid(Uuid::new_v4()),
        Command::ConnectAccount { provider: ProviderId::Local, reconnect_account_id: None },
    );
    let handle = core.submit(envelope).expect("connect submit");
    wait_for_command_terminal(&handle, Duration::from_secs(5)).expect("connect event");
}

pub(crate) fn connect_and_unlock(core: &TestCore, password: &str) {
    let envelope = CommandEnvelope::new(
        RequestId::from_uuid(Uuid::new_v4()),
        Command::ConnectAccount { provider: ProviderId::Local, reconnect_account_id: None },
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

pub(crate) fn connect_and_unlock_checked(core: &TestCore, password: &str) {
    let envelope = CommandEnvelope::new(
        RequestId::from_uuid(Uuid::new_v4()),
        Command::ConnectAccount { provider: ProviderId::Local, reconnect_account_id: None },
    );
    let handle = core.submit(envelope).expect("connect submit");
    let event = wait_for_command_terminal(&handle, Duration::from_secs(10)).expect("connect event");
    assert!(
        matches!(event, RequestEvent::Completed(CommandResult::AccountConnected { .. })),
        "connect failed: {event:?}"
    );

    let envelope = CommandEnvelope::new(
        RequestId::from_uuid(Uuid::new_v4()),
        Command::CreateVault {
            password: SecretString::new(password.to_owned()),
            encryption_default: types::EncryptionMode::Encrypted,
        },
    );
    let handle = core.submit(envelope).expect("create vault submit");
    let event =
        wait_for_command_terminal(&handle, Duration::from_secs(10)).expect("create vault event");
    assert!(
        matches!(event, RequestEvent::Completed(CommandResult::VaultCreated { .. })),
        "create vault failed: {event:?}"
    );

    let envelope = CommandEnvelope::new(
        RequestId::from_uuid(Uuid::new_v4()),
        Command::UnlockVault { password: SecretString::new(password.to_owned()) },
    );
    let handle = core.submit(envelope).expect("unlock submit");
    let event = wait_for_command_terminal(&handle, Duration::from_secs(10)).expect("unlock event");
    assert!(
        matches!(event, RequestEvent::Completed(CommandResult::VaultUnlocked { .. })),
        "unlock failed: {event:?}"
    );
}
