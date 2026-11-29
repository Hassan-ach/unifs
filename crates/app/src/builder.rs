use std::path::PathBuf;
use std::sync::atomic::AtomicU8;
use std::sync::Arc;

use async_broadcast::broadcast;
use async_channel::bounded;
use tokio::runtime::Runtime;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use db::Database;
use protocol::{CoreHandle, GlobalEvent};
use provider_api::ProviderFactory;
use provider_gdrive::{GDriveConfig, GDriveFactory};
use support::{AppConfig, Clock, Rng};

use crate::dispatch;
use crate::error::AppError;
use crate::ops::OperationRegistry;
use crate::ports::{
    AppRng, Browser, LocalFiles, SystemBrowser, SystemClock, SystemFiles, SystemRng,
};
use crate::state::{CoreSettings, CoreState};
use crate::sync_task;

fn open_database(path: Option<&PathBuf>, local: bool) -> Result<Database, db::Error> {
    match (path, local) {
        (Some(path), true) => Database::open_local(path),
        (Some(path), false) => Database::open(path),
        (None, true) => Database::open_in_memory_local(),
        (None, false) => Database::open_in_memory(),
    }
}

fn default_credstore() -> Arc<dyn credstore::CredStore> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        Arc::new(credstore::KeyringCredStore::new())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        Arc::new(credstore::MemoryCredStore::new())
    }
}

const DEFAULT_COMMAND_CAPACITY: usize = 64;
const DEFAULT_QUERY_CAPACITY: usize = 64;
const DEFAULT_EVENT_CAPACITY: usize = 256;

pub struct UnifsAppBuilder {
    config: AppConfig,
    database_path: Option<PathBuf>,
    local_database: bool,
    cache_dir: PathBuf,
    password_at_launch: bool,
    factory: Option<Arc<dyn ProviderFactory>>,
    gdrive: Option<GDriveConfig>,
    credstore: Option<Arc<dyn credstore::CredStore>>,
    clock: Option<Arc<dyn Clock>>,
    rng: Option<Box<dyn Rng + Send>>,
    files: Option<Arc<dyn LocalFiles>>,
    browser: Option<Arc<dyn Browser>>,
    video_decoder: Option<Arc<dyn crate::ports::VideoFrameDecoder>>,
    command_capacity: usize,
    query_capacity: usize,
    event_capacity: usize,
}

impl Default for UnifsAppBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl UnifsAppBuilder {
    pub fn new() -> Self {
        Self {
            config: AppConfig::defaults(),
            database_path: None,
            local_database: false,
            cache_dir: std::env::temp_dir().join("unifs-cache"),
            password_at_launch: false,
            factory: None,
            gdrive: None,
            credstore: None,
            clock: None,
            rng: None,
            files: None,
            browser: None,
            video_decoder: None,
            command_capacity: DEFAULT_COMMAND_CAPACITY,
            query_capacity: DEFAULT_QUERY_CAPACITY,
            event_capacity: DEFAULT_EVENT_CAPACITY,
        }
    }

    pub fn with_config(mut self, config: AppConfig) -> Self {
        self.config = config;
        self
    }

    pub fn with_database_path(mut self, path: Option<PathBuf>) -> Self {
        self.database_path = path;
        self
    }

    /// Opens the local-profile database flavor instead of the cloud one.
    pub fn with_local_database(mut self, enabled: bool) -> Self {
        self.local_database = enabled;
        self
    }

    pub fn with_cache_dir(mut self, path: PathBuf) -> Self {
        self.cache_dir = path;
        self
    }

    pub fn with_password_at_launch(mut self, enabled: bool) -> Self {
        self.password_at_launch = enabled;
        self
    }

    pub fn with_provider_factory(mut self, factory: Arc<dyn ProviderFactory>) -> Self {
        self.factory = Some(factory);
        self
    }

    pub fn with_gdrive(mut self, config: GDriveConfig) -> Self {
        self.gdrive = Some(config);
        self
    }

    pub fn with_credstore(mut self, store: Arc<dyn credstore::CredStore>) -> Self {
        self.credstore = Some(store);
        self
    }

    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = Some(clock);
        self
    }

    pub fn with_rng(mut self, rng: Box<dyn Rng + Send>) -> Self {
        self.rng = Some(rng);
        self
    }

    pub fn with_files(mut self, files: Arc<dyn LocalFiles>) -> Self {
        self.files = Some(files);
        self
    }

    pub fn with_browser(mut self, browser: Arc<dyn Browser>) -> Self {
        self.browser = Some(browser);
        self
    }

    pub fn with_video_decoder(mut self, decoder: Arc<dyn crate::ports::VideoFrameDecoder>) -> Self {
        self.video_decoder = Some(decoder);
        self
    }

    pub fn with_bus_capacity(mut self, commands: usize, queries: usize, events: usize) -> Self {
        self.command_capacity = commands;
        self.query_capacity = queries;
        self.event_capacity = events;
        self
    }

    pub fn build(self) -> Result<UnifsApp, AppError> {
        if self.command_capacity == 0 || self.query_capacity == 0 || self.event_capacity == 0 {
            return Err(AppError::InvalidBus);
        }
        let clock: Arc<dyn Clock> = self.clock.unwrap_or_else(|| Arc::new(SystemClock));
        let factory = match (self.factory, self.gdrive) {
            (Some(factory), _) => Some(factory),
            (None, Some(config)) => {
                if config.client_id.is_empty() || config.client_secret.is_empty() {
                    return Err(AppError::InvalidGDrive);
                }
                let http =
                    reqwest::Client::builder().build().map_err(|_| AppError::InvalidGDrive)?;
                Some(Arc::new(GDriveFactory::new(
                    config,
                    http,
                    Arc::clone(&clock),
                    Box::new(SystemRng),
                )) as Arc<dyn ProviderFactory>)
            }
            (None, None) => None,
        };
        let credstore = self.credstore.unwrap_or_else(default_credstore);
        let rng = AppRng::new(self.rng.unwrap_or_else(|| Box::new(SystemRng)));
        let files = self.files.unwrap_or_else(|| Arc::new(SystemFiles));
        let browser = self.browser.unwrap_or_else(|| Arc::new(SystemBrowser::new()));
        let database = open_database(self.database_path.as_ref(), self.local_database)?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|_| AppError::RuntimeStart)?;
        let (command_sender, command_receiver) = bounded(self.command_capacity);
        let (query_sender, query_receiver) = bounded(self.query_capacity);
        let (mut event_sender, event_receiver) = broadcast::<GlobalEvent>(self.event_capacity);
        event_sender.set_overflow(true);
        let shared_db = self
            .database_path
            .as_ref()
            .map(|path| {
                open_database(Some(path), self.local_database)
                    .map(|db| Arc::new(std::sync::Mutex::new(db)))
            })
            .transpose()?;
        let operations =
            Arc::new(OperationRegistry::with_persistence(shared_db.clone(), Arc::clone(&clock)));
        let recovery_shared = Arc::new(AtomicU8::new(0));
        let query_context = shared_db.map(|db| {
            Arc::new(crate::queries::QueryContext::new(
                db,
                Arc::clone(&operations),
                self.password_at_launch,
                Arc::clone(&recovery_shared),
                self.cache_dir.clone(),
                Arc::clone(&files),
            ))
        });
        let settings = CoreSettings {
            config: self.config.clone(),
            cache_dir: self.cache_dir,
            password_at_launch: self.password_at_launch,
        };
        let state = CoreState::new(
            settings,
            database,
            factory,
            credstore,
            clock,
            rng,
            files,
            browser,
            self.video_decoder,
            event_sender,
            Arc::clone(&operations),
            recovery_shared,
        )?;
        if let Some(context) = &query_context {
            context.sync(&state);
        }
        let state = Arc::new(tokio::sync::Mutex::new(state));
        let (shutdown_sender, shutdown_receiver) = watch::channel(false);
        let runtime_handle = runtime.handle().clone();
        let service = runtime.spawn(dispatch::serve(
            command_receiver,
            query_receiver,
            Arc::clone(&state),
            Arc::clone(&operations),
            query_context,
            runtime_handle.clone(),
            shutdown_receiver.clone(),
        ));
        let sync =
            runtime.spawn(sync_task::run(Arc::clone(&state), runtime_handle, shutdown_receiver));
        let handle = CoreHandle::new(command_sender, query_sender, event_receiver);
        Ok(UnifsApp {
            runtime: Some(runtime),
            handle,
            state,
            shutdown: shutdown_sender,
            service,
            sync,
        })
    }
}

pub struct UnifsApp {
    runtime: Option<Runtime>,
    handle: CoreHandle,
    state: Arc<tokio::sync::Mutex<CoreState>>,
    shutdown: watch::Sender<bool>,
    service: JoinHandle<()>,
    sync: JoinHandle<()>,
}

impl UnifsApp {
    pub fn handle(&self) -> CoreHandle {
        self.handle.clone()
    }

    pub fn protocol_version(&self) -> protocol::ProtocolVersion {
        self.handle.protocol_version()
    }

    pub async fn recover_interrupted(&self) -> Result<crate::RecoveryReport, AppError> {
        let mut state = self.state.lock().await;
        crate::recovery::recover_interrupted(&mut state).await
    }

    pub async fn resume_password_change(
        &self,
        current: &protocol::SecretString,
        new: &protocol::SecretString,
    ) -> Result<protocol::CommandResult, AppError> {
        let mut state = self.state.lock().await;
        let (request_id, _, _) = state
            .pending_key_journal(db::JournalKind::PasswordChange)?
            .ok_or(AppError::OperationNotFound)?;
        crate::vault_flow::change_password(
            &mut state,
            request_id,
            current.expose_secret().as_bytes(),
            new.expose_secret().as_bytes(),
        )
        .await
    }

    pub async fn rollback_recovery_replacement(&self) -> Result<(), AppError> {
        let mut state = self.state.lock().await;
        let Some((request_id, _, lookups)) =
            state.pending_key_journal(db::JournalKind::RecoverySetReplacement)?
        else {
            return Err(AppError::OperationNotFound);
        };
        let store = crate::commit::load_store(&mut state).await?;
        for lookup in lookups {
            if let Some(object) = store.find_recovery(&lookup).await? {
                store.delete(&object).await?;
            }
        }
        let entry = state.db.journal_entry(request_id)?.ok_or(AppError::OperationNotFound)?;
        let now = state.clock.now()?;
        let at = if now.unix_ms < entry.updated_at.unix_ms { entry.updated_at } else { now };
        state.db.mark_journal_failed(request_id, at)?;
        Ok(())
    }

    pub async fn scan_orphans(&self) -> Result<sync::OrphanPlan, AppError> {
        let mut state = self.state.lock().await;
        let mut listed = Vec::new();
        for account_id in state.accounts.keys().copied().collect::<Vec<_>>() {
            if let Ok(provider) = state.provider(account_id) {
                let location =
                    state.ensure_location(account_id, provider_api::LocationKind::Data).await?;
                let cancel = provider_api::CancelFlag::new();
                let mut token = None;
                loop {
                    let page = provider
                        .list_page(
                            &location,
                            &provider_api::PageRequest { page_size: 1000, page_token: token },
                            &cancel,
                        )
                        .await?;
                    listed.extend(page.items);
                    token = page.next_token;
                    if token.is_none() {
                        break;
                    }
                }
            }
        }
        let referenced =
            state.db.projection()?.parts.into_iter().map(|part| part.provider_object_id).collect();
        Ok(sync::plan_orphan_scan(
            &listed,
            &referenced,
            state.clock.now()?,
            state.config.orphan_safety_window(),
        ))
    }

    pub async fn backup_behind(&self) -> bool {
        self.state.lock().await.backup_behind
    }

    pub async fn resume_rotation(
        &self,
        password: &protocol::SecretString,
    ) -> Result<protocol::CommandResult, AppError> {
        let mut state = self.state.lock().await;
        let (request_id, _, _) = state
            .pending_key_journal(db::JournalKind::VaultKeyRotation)?
            .ok_or(AppError::OperationNotFound)?;
        crate::vault_flow::rotate_resume(
            &mut state,
            request_id,
            password.expose_secret().as_bytes(),
        )
        .await
    }

    pub fn shutdown(&mut self) {
        let _ = self.shutdown.send(true);
        self.service.abort();
        self.sync.abort();
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

impl Drop for UnifsApp {
    fn drop(&mut self) {
        self.shutdown();
    }
}
