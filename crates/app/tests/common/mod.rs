#![allow(clippy::expect_used, clippy::panic)]
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

use app::{AppError, Browser, LocalFiles, ReadHandle, UnifsApp, UnifsAppBuilder, WriteHandle};
use credstore::MemoryCredStore;
use protocol::{
    Command, CommandEnvelope, CommandHandle, CoreHandle, Query, QueryHandle, QueryReply,
};
use provider_api::{
    AuthHost, ConnectedAccount, Credentials, DisplayIdentifier, ProviderFactory, ProviderFuture,
    QuotaState,
};
use provider_local::{build_factory, MockFactory};
use support::{build_config, AppConfig, Clock, ConfigValue};
use testkit::{build_fixed_rng, build_manual_clock, ManualClock};
use types::RequestId;
use uuid::Uuid;

pub const START_MS: i64 = 1_700_000_000_000;
pub const PASSWORD: &str = "correct horse battery staple";
pub const NEW_PASSWORD: &str = "a different long password";

type ReadGate = Arc<(Mutex<bool>, Condvar)>;

pub struct MemoryFiles {
    files: Arc<Mutex<BTreeMap<PathBuf, Vec<u8>>>>,
    reads_blocked: Mutex<Option<ReadGate>>,
    failed_writes: Mutex<std::collections::BTreeSet<PathBuf>>,
}

impl MemoryFiles {
    pub fn new() -> Self {
        Self {
            files: Arc::new(Mutex::new(BTreeMap::new())),
            reads_blocked: Mutex::new(None),
            failed_writes: Mutex::new(std::collections::BTreeSet::new()),
        }
    }

    pub fn fail_write(&self, path: &str) {
        self.failed_writes.lock().expect("writes").insert(PathBuf::from(path));
    }

    fn write_fails(&self, path: &Path) -> bool {
        self.failed_writes.lock().expect("writes").iter().any(|failed| path.starts_with(failed))
    }

    pub fn block_reads(&self) -> ReadGate {
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        *self.reads_blocked.lock().expect("gate") = Some(Arc::clone(&gate));
        gate
    }

    pub fn wait_for_release(&self) {
        let gate = self.reads_blocked.lock().expect("gate").clone();
        if let Some(gate) = gate {
            let (released, condition) = &*gate;
            let mut released = released.lock().expect("gate state");
            while !*released {
                released = condition.wait(released).expect("gate wait");
            }
        }
    }

    pub fn release_reads(gate: &ReadGate) {
        *gate.0.lock().expect("gate state") = true;
        gate.1.notify_all();
    }

    pub fn put(&self, path: &str, bytes: &[u8]) {
        self.files.lock().expect("files").insert(PathBuf::from(path), bytes.to_vec());
    }

    pub fn get(&self, path: &str) -> Option<Vec<u8>> {
        self.files.lock().expect("files").get(&PathBuf::from(path)).cloned()
    }
}

struct MemoryRead {
    bytes: Vec<u8>,
    position: usize,
}

impl ReadHandle for MemoryRead {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, AppError> {
        let remaining = self.bytes.get(self.position..).ok_or(AppError::FileRead)?;
        let length = remaining.len().min(out.len());
        let source = remaining.get(..length).ok_or(AppError::FileRead)?;
        let destination = out.get_mut(..length).ok_or(AppError::FileRead)?;
        destination.copy_from_slice(source);
        self.position += length;
        Ok(length)
    }
}

struct MemoryWrite {
    files: Arc<Mutex<BTreeMap<PathBuf, Vec<u8>>>>,
    path: PathBuf,
    bytes: Vec<u8>,
}

impl WriteHandle for MemoryWrite {
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), AppError> {
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<(), AppError> {
        self.files.lock().map_err(|_| AppError::FileWrite)?.insert(self.path, self.bytes);
        Ok(())
    }
}

impl LocalFiles for MemoryFiles {
    fn read(&self, path: &Path) -> Result<Vec<u8>, AppError> {
        self.wait_for_release();
        self.files
            .lock()
            .map_err(|_| AppError::FileRead)?
            .get(path)
            .cloned()
            .ok_or(AppError::FileRead)
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), AppError> {
        if self.write_fails(path) {
            return Err(AppError::FileWrite);
        }
        self.files
            .lock()
            .map_err(|_| AppError::FileWrite)?
            .insert(path.to_path_buf(), bytes.to_vec());
        Ok(())
    }

    fn ensure_dir(&self, _path: &Path) -> Result<(), AppError> {
        Ok(())
    }

    fn open_read(&self, path: &Path) -> Result<Box<dyn ReadHandle>, AppError> {
        self.wait_for_release();
        let bytes = self.read(path)?;
        Ok(Box::new(MemoryRead { bytes, position: 0 }))
    }

    fn open_write(&self, path: &Path) -> Result<Box<dyn WriteHandle>, AppError> {
        if self.write_fails(path) {
            return Err(AppError::FileWrite);
        }
        Ok(Box::new(MemoryWrite {
            files: Arc::clone(&self.files),
            path: path.to_path_buf(),
            bytes: Vec::new(),
        }))
    }

    fn size(&self, path: &Path) -> Result<u64, AppError> {
        let files = self.files.lock().map_err(|_| AppError::FileRead)?;
        let bytes = files.get(path).ok_or(AppError::FileRead)?;
        Ok(u64::try_from(bytes.len()).unwrap_or(u64::MAX))
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), AppError> {
        let mut files = self.files.lock().map_err(|_| AppError::FileWrite)?;
        let bytes = files.remove(from).ok_or(AppError::FileWrite)?;
        files.insert(to.to_path_buf(), bytes);
        Ok(())
    }

    fn remove(&self, path: &Path) -> Result<(), AppError> {
        self.files.lock().map_err(|_| AppError::FileWrite)?.remove(path);
        Ok(())
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, AppError> {
        let files = self.files.lock().map_err(|_| AppError::FileRead)?;
        Ok(files.keys().filter(|key| key.parent() == Some(path)).cloned().collect())
    }
}

pub struct RecordingBrowser {
    urls: Mutex<Vec<String>>,
}

impl RecordingBrowser {
    pub fn new() -> Self {
        Self { urls: Mutex::new(Vec::new()) }
    }

    pub fn urls(&self) -> Vec<String> {
        self.urls.lock().expect("urls").clone()
    }
}

impl Browser for RecordingBrowser {
    fn open(&self, url: &str) -> Result<(), AppError> {
        self.urls.lock().map_err(|_| AppError::BrowserOpen)?.push(url.to_owned());
        Ok(())
    }
}

pub struct StableIdentityFactory {
    pub inner: Arc<MockFactory>,
    identity: Mutex<Option<(DisplayIdentifier, Credentials)>>,
}

impl Default for StableIdentityFactory {
    fn default() -> Self {
        Self { inner: default_factory(&default_clock(), DEFAULT_QUOTA), identity: Mutex::new(None) }
    }
}

impl ProviderFactory for StableIdentityFactory {
    fn identify(&self) -> provider_api::ProviderId {
        self.inner.identify()
    }

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        Box::pin(async move {
            let initial = self.inner.authorize(host).await?;
            let mut identity = self.identity.lock().map_err(|_| provider_api::Error::internal())?;
            if let Some((display, credentials)) = identity.as_ref() {
                return Ok(ConnectedAccount {
                    display_identifier: display.clone(),
                    credentials: credentials.clone(),
                    provider: self.inner.restore(credentials.bytes())?,
                });
            }
            *identity = Some((initial.display_identifier.clone(), initial.credentials.clone()));
            Ok(initial)
        })
    }

    fn restore(
        &self,
        credentials: &[u8],
    ) -> Result<Box<dyn provider_api::StorageProvider>, provider_api::Error> {
        self.inner.restore(credentials)
    }
}

pub struct Harness {
    pub app: UnifsApp,
    pub handle: CoreHandle,
    pub clock: Arc<ManualClock>,
    pub factory: Arc<MockFactory>,
    pub credstore: Arc<MemoryCredStore>,
    pub files: Arc<MemoryFiles>,
    pub browser: Arc<RecordingBrowser>,
    pub password_at_launch: bool,
    pub log_dir: PathBuf,
}

pub fn test_config() -> AppConfig {
    test_config_with_retries(1)
}

pub fn test_config_with_retries(retries: u32) -> AppConfig {
    build_config([
        ("sync.poll_interval", ConfigValue::U64(20)),
        ("transport.max_retries", ConfigValue::U32(retries)),
        ("transport.piece_size", ConfigValue::U32(1)),
        ("placement.headroom", ConfigValue::U64(0)),
        ("argon2.memory_kib", ConfigValue::U32(19_456)),
        ("argon2.iterations", ConfigValue::U32(2)),
        ("argon2.parallelism", ConfigValue::U32(1)),
    ])
    .expect("config")
}

pub fn quiet_test_config() -> AppConfig {
    build_config([
        ("sync.poll_interval", ConfigValue::U64(3_600_000)),
        ("transport.max_retries", ConfigValue::U32(1)),
        ("transport.piece_size", ConfigValue::U32(1)),
        ("placement.headroom", ConfigValue::U64(0)),
        ("argon2.memory_kib", ConfigValue::U32(19_456)),
        ("argon2.iterations", ConfigValue::U32(2)),
        ("argon2.parallelism", ConfigValue::U32(1)),
        ("compaction.max_records", ConfigValue::U32(100)),
    ])
    .expect("config")
}

pub fn thumbnail_upload_config() -> AppConfig {
    build_config([
        ("sync.poll_interval", ConfigValue::U64(3_600_000)),
        ("transport.max_retries", ConfigValue::U32(1)),
        ("transport.piece_size", ConfigValue::U32(4096)),
        ("placement.headroom", ConfigValue::U64(0)),
        ("argon2.memory_kib", ConfigValue::U32(19_456)),
        ("argon2.iterations", ConfigValue::U32(2)),
        ("argon2.parallelism", ConfigValue::U32(1)),
    ])
    .expect("config")
}

pub fn eager_compaction_config() -> AppConfig {
    build_config([
        ("sync.poll_interval", ConfigValue::U64(3_600_000)),
        ("transport.max_retries", ConfigValue::U32(1)),
        ("transport.piece_size", ConfigValue::U32(1)),
        ("placement.headroom", ConfigValue::U64(0)),
        ("argon2.memory_kib", ConfigValue::U32(19_456)),
        ("argon2.iterations", ConfigValue::U32(2)),
        ("argon2.parallelism", ConfigValue::U32(1)),
        ("compaction.max_records", ConfigValue::U32(1)),
    ])
    .expect("config")
}

const DEFAULT_QUOTA: QuotaState = QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 };

fn default_clock() -> Arc<ManualClock> {
    Arc::new(build_manual_clock(START_MS).expect("clock"))
}

fn default_factory(clock: &Arc<ManualClock>, quota: QuotaState) -> Arc<MockFactory> {
    Arc::new(build_factory(Arc::clone(clock) as Arc<dyn Clock>, 1, true, quota).expect("factory"))
}

pub fn build_harness() -> Harness {
    build_harness_with_quota(DEFAULT_QUOTA)
}

pub fn build_harness_with_quota(quota: QuotaState) -> Harness {
    let clock = default_clock();
    let factory = default_factory(&clock, quota);
    assemble_harness(
        None,
        false,
        clock,
        factory,
        None,
        Arc::new(MemoryCredStore::new()),
        Arc::new(MemoryFiles::new()),
        Arc::new(RecordingBrowser::new()),
        None,
        128,
        test_config_with_retries(1),
    )
}

pub fn build_harness_with_decoder(decoder: Arc<dyn app::VideoFrameDecoder>) -> Harness {
    let clock = default_clock();
    let factory = default_factory(&clock, DEFAULT_QUOTA);
    assemble_harness(
        None,
        false,
        clock,
        factory,
        None,
        Arc::new(MemoryCredStore::new()),
        Arc::new(MemoryFiles::new()),
        Arc::new(RecordingBrowser::new()),
        Some(decoder),
        128,
        test_config(),
    )
}

pub fn build_harness_with_files_and_capacity(
    files: Arc<MemoryFiles>,
    command_capacity: usize,
) -> Harness {
    let clock = default_clock();
    let factory = default_factory(&clock, DEFAULT_QUOTA);
    assemble_harness(
        None,
        false,
        clock,
        factory,
        None,
        Arc::new(MemoryCredStore::new()),
        files,
        Arc::new(RecordingBrowser::new()),
        None,
        command_capacity,
        test_config(),
    )
}

pub fn build_harness_quiet() -> Harness {
    build_harness_with_config(quiet_test_config())
}

pub fn build_harness_with_config(config: AppConfig) -> Harness {
    build_harness_with_policy(config, false)
}

pub fn build_harness_with_launch_policy(password_at_launch: bool) -> Harness {
    build_harness_with_policy(test_config(), password_at_launch)
}

pub fn build_harness_with_policy(config: AppConfig, password_at_launch: bool) -> Harness {
    let clock = default_clock();
    let factory = default_factory(&clock, DEFAULT_QUOTA);
    assemble_harness(
        None,
        password_at_launch,
        clock,
        factory,
        None,
        Arc::new(MemoryCredStore::new()),
        Arc::new(MemoryFiles::new()),
        Arc::new(RecordingBrowser::new()),
        None,
        128,
        config,
    )
}

pub fn build_harness_at(path: PathBuf, retries: u32) -> Harness {
    build_harness_at_with_policy(path, retries, false)
}

pub fn build_harness_at_with_config(path: PathBuf, config: AppConfig) -> Harness {
    let clock = default_clock();
    let factory = default_factory(&clock, DEFAULT_QUOTA);
    assemble_harness(
        Some(path),
        false,
        clock,
        factory,
        None,
        Arc::new(MemoryCredStore::new()),
        Arc::new(MemoryFiles::new()),
        Arc::new(RecordingBrowser::new()),
        None,
        128,
        config,
    )
}

pub fn build_harness_at_quiet(path: PathBuf) -> Harness {
    let clock = default_clock();
    let factory = default_factory(&clock, DEFAULT_QUOTA);
    assemble_harness(
        Some(path),
        false,
        clock,
        factory,
        None,
        Arc::new(MemoryCredStore::new()),
        Arc::new(MemoryFiles::new()),
        Arc::new(RecordingBrowser::new()),
        None,
        128,
        quiet_test_config(),
    )
}

pub fn build_harness_at_with_policy(
    path: PathBuf,
    retries: u32,
    password_at_launch: bool,
) -> Harness {
    let clock = default_clock();
    let factory = default_factory(&clock, DEFAULT_QUOTA);
    assemble_harness(
        Some(path),
        password_at_launch,
        clock,
        factory,
        None,
        Arc::new(MemoryCredStore::new()),
        Arc::new(MemoryFiles::new()),
        Arc::new(RecordingBrowser::new()),
        None,
        128,
        test_config_with_retries(retries),
    )
}

pub fn build_harness_at_with_factory(
    path: PathBuf,
    factory: &Arc<StableIdentityFactory>,
    credstore: Arc<MemoryCredStore>,
) -> Harness {
    assemble_harness(
        Some(path),
        false,
        default_clock(),
        Arc::clone(&factory.inner),
        Some(Arc::clone(factory) as Arc<dyn ProviderFactory>),
        credstore,
        Arc::new(MemoryFiles::new()),
        Arc::new(RecordingBrowser::new()),
        None,
        128,
        test_config_with_retries(1),
    )
}

pub fn temp_database_path() -> PathBuf {
    std::env::temp_dir().join(format!("unifs-app-{}.sqlite", Uuid::new_v4()))
}

pub fn cache_path(reference: &str) -> String {
    std::env::temp_dir().join("unifs-cache").join(reference).to_string_lossy().into_owned()
}

#[allow(clippy::too_many_arguments)]
fn assemble_harness(
    path: Option<PathBuf>,
    password_at_launch: bool,
    clock: Arc<ManualClock>,
    factory: Arc<MockFactory>,
    provider_factory: Option<Arc<dyn ProviderFactory>>,
    credstore: Arc<MemoryCredStore>,
    files: Arc<MemoryFiles>,
    browser: Arc<RecordingBrowser>,
    decoder: Option<Arc<dyn app::VideoFrameDecoder>>,
    command_capacity: usize,
    config: AppConfig,
) -> Harness {
    let log_dir = std::env::temp_dir().join(format!("unifs-logs-{}", Uuid::new_v4()));
    let provider_factory =
        provider_factory.unwrap_or_else(|| Arc::clone(&factory) as Arc<dyn ProviderFactory>);
    let mut builder = UnifsAppBuilder::in_memory()
        .with_config(config)
        .with_database_path(path)
        .with_provider_factory(provider_factory)
        .with_clock(Arc::clone(&clock) as Arc<dyn Clock>)
        .with_rng(Box::new(build_fixed_rng(42)))
        .with_credstore(credstore.clone())
        .with_files(files.clone())
        .with_browser(browser.clone())
        .with_log_dir(log_dir.clone())
        .with_password_at_launch(password_at_launch)
        .with_bus_capacity(command_capacity, 128, 512);
    if let Some(decoder) = decoder {
        builder = builder.with_video_decoder(decoder);
    }
    let app = builder.build().expect("app");
    let handle = app.handle();
    Harness { app, handle, clock, factory, credstore, files, browser, password_at_launch, log_dir }
}

impl Harness {
    pub fn restart(&self, path: PathBuf, retries: u32) -> Harness {
        self.restart_with_config(path, test_config_with_retries(retries))
    }

    pub fn restart_with_config(&self, path: PathBuf, config: AppConfig) -> Harness {
        assemble_harness(
            Some(path),
            self.password_at_launch,
            Arc::clone(&self.clock),
            Arc::clone(&self.factory),
            None,
            Arc::clone(&self.credstore),
            Arc::clone(&self.files),
            Arc::clone(&self.browser),
            None,
            128,
            config,
        )
    }

    pub fn request_id(&self) -> RequestId {
        RequestId::from_uuid(Uuid::new_v4())
    }

    pub fn submit(&self, command: Command) -> CommandHandle {
        self.submit_with_id(self.request_id(), command)
    }

    pub fn submit_with_id(&self, request_id: RequestId, command: Command) -> CommandHandle {
        self.handle.submit(CommandEnvelope::new(request_id, command)).expect("submit")
    }

    pub async fn submit_and_wait(&self, command: Command) -> Vec<protocol::RequestEvent> {
        self.submit_and_wait_with_id(self.request_id(), command).await
    }

    pub async fn submit_and_wait_with_id(
        &self,
        request_id: RequestId,
        command: Command,
    ) -> Vec<protocol::RequestEvent> {
        self.wait(self.submit_with_id(request_id, command)).await
    }

    pub async fn wait(&self, handle: CommandHandle) -> Vec<protocol::RequestEvent> {
        let mut events = Vec::new();
        loop {
            let event = handle.event_receiver().recv().await.expect("request event");
            let terminal = event.is_terminal();
            events.push(event);
            if terminal {
                return events;
            }
        }
    }

    pub async fn query(&self, query: Query) -> QueryReply {
        self.query_handle(query).await
    }

    pub async fn query_handle(&self, query: Query) -> QueryReply {
        let handle: QueryHandle = self.handle.query(query).expect("query");
        handle.reply_receiver().recv().await.expect("query reply")
    }
}

pub fn terminal(events: &[protocol::RequestEvent]) -> &protocol::RequestEvent {
    events.last().expect("terminal")
}

pub fn completed(events: &[protocol::RequestEvent]) -> &protocol::CommandResult {
    match terminal(events) {
        protocol::RequestEvent::Completed(result) => result,
        other => panic!("expected completed, got {other:?}"),
    }
}

pub fn failed(events: &[protocol::RequestEvent]) -> &protocol::ErrorDto {
    match terminal(events) {
        protocol::RequestEvent::Failed(error) => error,
        other => panic!("expected failed, got {other:?}"),
    }
}
