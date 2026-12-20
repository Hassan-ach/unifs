use std::path::PathBuf;
use std::sync::atomic::AtomicU8;
use std::sync::Arc;

use async_broadcast::broadcast;
use async_channel::bounded;
use tokio::sync::watch;

use db::Database;
use protocol::{CoreHandle, GlobalEvent};
use provider_api::ProviderFactory;
use provider_gdrive::{GDriveConfig, GDriveFactory};
use support::{AppConfig, Clock, Rng};
use types::ProviderId;

use crate::dispatch;
use crate::error::AppError;
use crate::ops::OperationRegistry;
use crate::ports::{
    AppRng, Browser, LocalFiles, SystemBrowser, SystemClock, SystemFiles, SystemRng,
};
use crate::state::{CoreSettings, CoreState};
use crate::sync_task;

mod app;

pub use app::UnifsApp;

fn open_database(path: Option<&PathBuf>, local: bool) -> Result<Database, db::Error> {
    match (path, local) {
        (Some(path), true) => Database::open_local(path),
        (Some(path), false) => Database::open(path),
        (None, true) => Database::open_in_memory_local(),
        (None, false) => Database::open_in_memory(),
    }
}

fn default_credstore() -> Arc<dyn credstore::CredStore> {
    Arc::new(credstore::KeyringCredStore::new())
}

const DEFAULT_COMMAND_CAPACITY: usize = 64;
const DEFAULT_QUERY_CAPACITY: usize = 64;
const DEFAULT_EVENT_CAPACITY: usize = 256;

pub struct UnifsAppBuilder {
    config: AppConfig,
    database_path: Option<PathBuf>,
    local_database: bool,
    cache_dir: PathBuf,
    log_dir: PathBuf,
    password_at_launch: bool,
    config_warnings: Vec<String>,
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
    pub fn in_memory() -> Self {
        Self::new().with_credstore(Arc::new(credstore::MemoryCredStore::new()))
    }

    pub fn daemon() -> Self {
        Self::new().with_bus_capacity(128, 128, 512)
    }

    pub fn new() -> Self {
        Self {
            config: AppConfig::defaults(),
            database_path: None,
            local_database: false,
            cache_dir: std::env::temp_dir().join("unifs-cache"),
            log_dir: std::env::temp_dir().join("unifs-logs"),
            password_at_launch: false,
            config_warnings: Vec::new(),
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

    pub fn with_local_database(mut self, enabled: bool) -> Self {
        self.local_database = enabled;
        self
    }

    pub fn with_cache_dir(mut self, path: PathBuf) -> Self {
        self.cache_dir = path;
        self
    }

    pub fn with_log_dir(mut self, path: PathBuf) -> Self {
        self.log_dir = path;
        self
    }

    pub fn with_password_at_launch(mut self, enabled: bool) -> Self {
        self.password_at_launch = enabled;
        self
    }

    pub fn with_config_warnings(mut self, warnings: Vec<String>) -> Self {
        self.config_warnings = warnings;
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
        let (factory, provider_identity) = match (self.factory, self.gdrive) {
            (Some(factory), _) => {
                let identity = factory.identify();
                (Some(factory), Some(identity))
            }
            (None, Some(config)) => {
                if config.client_id.is_empty() || config.client_secret.is_empty() {
                    return Err(AppError::InvalidGDrive);
                }
                let http =
                    reqwest::Client::builder().build().map_err(|_| AppError::InvalidGDrive)?;
                let identity = ProviderId::Gdrive;
                (
                    Some(Arc::new(GDriveFactory::new(
                        config,
                        http,
                        Arc::clone(&clock),
                        Box::new(SystemRng),
                    )) as Arc<dyn ProviderFactory>),
                    Some(identity),
                )
            }
            (None, None) => (None, None),
        };
        if self.local_database {
            let is_local = matches!(provider_identity, Some(ProviderId::Local));
            if !is_local {
                return Err(AppError::UnsupportedProvider);
            }
        }
        let credstore = self.credstore.unwrap_or_else(default_credstore);
        let rng = AppRng::new(self.rng.unwrap_or_else(|| Box::new(SystemRng)));
        let files = self.files.unwrap_or_else(|| Arc::new(SystemFiles));
        let browser = self.browser.unwrap_or_else(|| Arc::new(SystemBrowser::new()));
        let database = open_database(self.database_path.as_ref(), self.local_database)?;
        if self.database_path.is_some() {
            crate::commit::sweep_thumbnail_cache(&self.cache_dir, files.as_ref(), &database);
        }
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|_| AppError::RuntimeStart)?;
        let (command_sender, command_receiver) = bounded(self.command_capacity);
        let (query_sender, query_receiver) = bounded(self.query_capacity);
        let (mut event_sender, event_receiver) = broadcast::<GlobalEvent>(self.event_capacity);
        event_sender.set_overflow(true);
        let shared_db =
            self.database_path.as_ref().map(|_| Arc::new(std::sync::Mutex::new(database.clone())));
        let operations =
            Arc::new(OperationRegistry::with_persistence(shared_db.clone(), Arc::clone(&clock)));
        let recovery_shared = Arc::new(AtomicU8::new(0));
        let query_context = shared_db.map(|db| {
            Arc::new(crate::queries::QueryContext::new(
                db,
                Arc::clone(&operations),
                self.password_at_launch,
                self.config_warnings.clone(),
                Arc::clone(&recovery_shared),
                self.cache_dir.clone(),
                self.log_dir.clone(),
                Arc::clone(&files),
            ))
        });
        let settings = CoreSettings {
            config: self.config.clone(),
            cache_dir: self.cache_dir,
            log_dir: self.log_dir,
            password_at_launch: self.password_at_launch,
            config_warnings: self.config_warnings,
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
