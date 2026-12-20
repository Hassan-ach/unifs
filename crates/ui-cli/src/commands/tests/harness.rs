use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use app::{load_config_from, sleep_ms, SystemClock, SystemRng, UnifsApp, UnifsAppBuilder};
use ipc::{Client, Server};
use protocol::{
    Command, CommandEnvelope, CommandHandle, CommandResult, CoreHandle, ProtocolError, Query,
    QueryHandle, QueryReply, QueryResult, RequestEvent, SecretString,
};
use provider_api::{Clock, ProviderFactory, ProviderFuture, QuotaState};
use provider_local::{build_dev_factory_with_reporter, PersistReporter, Sleeper};
use types::{ProviderId, RequestId};
use uuid::Uuid;

use crate::backend;

const LOCAL_ALIGNMENT: u64 = 262_144;
const LOCAL_TOTAL_BYTES: u64 = 10 * 1024 * 1024 * 1024;
const LOCAL_AUTHORIZE_DELAY_MS: u64 = 0;
const LOCAL_ROOT_NAME: &str = "local-provider";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);

struct AppSleeper;

impl Sleeper for AppSleeper {
    fn sleep(&self, millis: u64) -> ProviderFuture<'static, ()> {
        Box::pin(async move {
            sleep_ms(millis).await;
            Ok(())
        })
    }
}

struct TracingReporter;

impl PersistReporter for TracingReporter {
    fn report(&self, message: &str) {
        tracing::warn!(detail = message, "local provider state problem");
    }
}

pub(crate) fn build_core_local_for_test(data_dir: PathBuf) -> Result<UnifsApp, app::AppError> {
    let loaded = load_config_from(Path::new("/nonexistent-un-cli-test.toml"));
    std::fs::create_dir_all(&data_dir).map_err(|_| app::AppError::PersistenceUnavailable)?;
    let database = data_dir.join("unifs.sqlite");
    let cache = data_dir.join("cache");
    let log_dir = data_dir.join("logs");
    let root = data_dir.join(LOCAL_ROOT_NAME);
    let factory = build_dev_factory_with_reporter(
        Arc::new(SystemClock) as Arc<dyn Clock>,
        LOCAL_ALIGNMENT,
        true,
        QuotaState::Finite { total_bytes: LOCAL_TOTAL_BYTES, used_bytes: 0 },
        root,
        LOCAL_AUTHORIZE_DELAY_MS,
        Arc::new(AppSleeper),
        Box::new(SystemRng),
        Arc::new(TracingReporter),
    )?;
    UnifsAppBuilder::in_memory()
        .with_config(loaded.config)
        .with_database_path(Some(database))
        .with_cache_dir(cache)
        .with_log_dir(log_dir)
        .with_local_database(true)
        .with_provider_factory(Arc::new(factory) as Arc<dyn ProviderFactory>)
        .build()
}

static DIR_COUNTER: AtomicU64 = AtomicU64::new(0);
static SOCKET_COUNTER: AtomicU64 = AtomicU64::new(0);

struct DaemonGuard {
    _runtime: tokio::runtime::Runtime,
    _server: tokio::task::JoinHandle<()>,
    _data_dir: PathBuf,
    _app: app::UnifsApp,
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
    std::env::temp_dir().join(format!("un-cli-test-{}-{n}", std::process::id()))
}

pub(crate) fn build_daemon_core(data_dir: PathBuf) -> TestCore {
    let _ = std::fs::remove_dir_all(&data_dir);
    let app = build_core_local_for_test(data_dir.clone()).expect("failed to build local test app");
    let runtime =
        tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
    let (socket, _app, server) = runtime.block_on(spawn_ipc_server(app));
    let core = runtime
        .block_on(async { Client::connect(&socket).await })
        .expect("ipc connect")
        .into_handle();
    TestCore {
        core,
        _guard: DaemonGuard { _runtime: runtime, _server: server, _data_dir: data_dir, _app },
    }
}

async fn spawn_ipc_server(
    app: app::UnifsApp,
) -> (PathBuf, app::UnifsApp, tokio::task::JoinHandle<()>) {
    let n = SOCKET_COUNTER.fetch_add(1, Ordering::Relaxed);
    let socket = std::env::temp_dir().join(format!("unifs-cli-{}-{n}.sock", std::process::id()));
    let server = Server::bind(app.handle(), socket.clone(), 64).expect("bind daemon listener");
    let handle = tokio::spawn(async move {
        let _ = server.run().await;
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    (socket, app, handle)
}

pub(crate) fn wait_for_query_result(
    handle: &QueryHandle,
    timeout: Duration,
) -> Result<QueryResult, backend::QueryFailure> {
    let start = std::time::Instant::now();
    while start.elapsed() < timeout {
        match handle.try_receive() {
            Ok(Some(QueryReply::Ok(result))) => return Ok(result),
            Ok(Some(QueryReply::Failed(error))) => {
                return Err(backend::QueryFailure::Failed(Box::new(error)));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => return Err(backend::QueryFailure::Closed),
        }
    }
    Err(backend::QueryFailure::Timeout)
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
    wait_for_command_terminal(&handle, COMMAND_TIMEOUT).expect("connect event");
}

pub(crate) fn connect_and_unlock(core: &TestCore, password: &str) {
    let envelope = CommandEnvelope::new(
        RequestId::from_uuid(Uuid::new_v4()),
        Command::ConnectAccount { provider: ProviderId::Local, reconnect_account_id: None },
    );
    let handle = core.submit(envelope).expect("connect submit");
    wait_for_command_terminal(&handle, COMMAND_TIMEOUT).expect("connect event");

    let envelope = CommandEnvelope::new(
        RequestId::from_uuid(Uuid::new_v4()),
        Command::CreateVault {
            password: SecretString::new(password.to_owned()),
            encryption_default: types::EncryptionMode::Encrypted,
        },
    );
    let handle = core.submit(envelope).expect("create vault submit");
    wait_for_command_terminal(&handle, COMMAND_TIMEOUT).expect("create vault event");

    let envelope = CommandEnvelope::new(
        RequestId::from_uuid(Uuid::new_v4()),
        Command::UnlockVault { password: SecretString::new(password.to_owned()) },
    );
    let handle = core.submit(envelope).expect("unlock submit");
    wait_for_command_terminal(&handle, COMMAND_TIMEOUT).expect("unlock event");
}

pub(crate) fn connect_and_unlock_checked(core: &TestCore, password: &str) {
    let envelope = CommandEnvelope::new(
        RequestId::from_uuid(Uuid::new_v4()),
        Command::ConnectAccount { provider: ProviderId::Local, reconnect_account_id: None },
    );
    let handle = core.submit(envelope).expect("connect submit");
    let event = wait_for_command_terminal(&handle, COMMAND_TIMEOUT).expect("connect event");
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
    let event = wait_for_command_terminal(&handle, COMMAND_TIMEOUT).expect("create vault event");
    assert!(
        matches!(event, RequestEvent::Completed(CommandResult::VaultCreated { .. })),
        "create vault failed: {event:?}"
    );

    let envelope = CommandEnvelope::new(
        RequestId::from_uuid(Uuid::new_v4()),
        Command::UnlockVault { password: SecretString::new(password.to_owned()) },
    );
    let handle = core.submit(envelope).expect("unlock submit");
    let event = wait_for_command_terminal(&handle, COMMAND_TIMEOUT).expect("unlock event");
    assert!(
        matches!(event, RequestEvent::Completed(CommandResult::VaultUnlocked { .. })),
        "unlock failed: {event:?}"
    );
}
