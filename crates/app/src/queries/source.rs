use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use protocol::{FlagReason, OperationSummaryDetailed, SessionState};
use types::NodeId;

use crate::error::AppError;
use crate::ops::OperationRegistry;
use crate::ports::LocalFiles;
use crate::state::CoreState;

pub(crate) struct QueryContext {
    pub(crate) db: Arc<Mutex<db::Database>>,
    pub(crate) operations: Arc<OperationRegistry>,
    pub(crate) recovery_present: Arc<AtomicU8>,
    pub(crate) password_at_launch: bool,
    pub(crate) config_warnings: Vec<String>,
    pub(crate) flag_reasons: Mutex<BTreeMap<NodeId, FlagReason>>,
    pub(crate) vault_id: Mutex<Option<types::VaultId>>,
    pub(crate) session_state: Mutex<SessionState>,
    pub(crate) cache_dir: std::path::PathBuf,
    pub(crate) log_dir: std::path::PathBuf,
    pub(crate) files: Arc<dyn LocalFiles>,
}

impl QueryContext {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        db: Arc<Mutex<db::Database>>,
        operations: Arc<OperationRegistry>,
        password_at_launch: bool,
        config_warnings: Vec<String>,
        recovery_present: Arc<AtomicU8>,
        cache_dir: std::path::PathBuf,
        log_dir: std::path::PathBuf,
        files: Arc<dyn LocalFiles>,
    ) -> Self {
        Self {
            db,
            operations,
            recovery_present,
            password_at_launch,
            config_warnings,
            flag_reasons: Mutex::new(BTreeMap::new()),
            vault_id: Mutex::new(None),
            session_state: Mutex::new(SessionState::NoVault),
            cache_dir,
            log_dir,
            files,
        }
    }

    pub(crate) fn sync(&self, state: &CoreState) {
        if let Ok(mut flags) = self.flag_reasons.lock() {
            *flags = state.flag_reasons.clone();
        }
        if let Ok(mut vault_id) = self.vault_id.lock() {
            *vault_id = state.context_vault_id();
        }
        if let Ok(mut session_state) = self.session_state.lock() {
            *session_state = state.bus_session_state();
        }
    }

    pub(crate) fn vault_id(&self) -> Option<types::VaultId> {
        self.vault_id.lock().ok().and_then(|vault_id| *vault_id)
    }
}

pub(crate) trait QuerySource {
    fn with_db<T>(
        &self,
        read: impl FnOnce(&db::Database) -> Result<T, AppError>,
    ) -> Result<T, AppError>;

    fn operations(&self) -> &OperationRegistry;

    fn operations_detailed(&self) -> Vec<OperationSummaryDetailed> {
        self.operations().operations_detailed()
    }

    fn recovery_present(&self) -> u8;

    fn recovery_acknowledged(&self) -> Result<bool, AppError>;

    fn password_at_launch(&self) -> bool;

    fn config_warnings(&self) -> &[String];

    fn flag_reason(&self, node_id: &NodeId) -> Result<Option<FlagReason>, AppError>;

    fn session_state(&self) -> Result<SessionState, AppError>;

    fn thumbnail(&self, node_id: &NodeId) -> Result<Option<Vec<u8>>, AppError>;

    fn log_dir(&self) -> &std::path::Path;
}

impl QuerySource for CoreState {
    fn with_db<T>(
        &self,
        read: impl FnOnce(&db::Database) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        read(&self.db)
    }

    fn operations(&self) -> &OperationRegistry {
        &self.operations
    }

    fn recovery_present(&self) -> u8 {
        self.recovery_shared.load(Ordering::Relaxed)
    }

    fn recovery_acknowledged(&self) -> Result<bool, AppError> {
        let Some(vault_id) = self.context_vault_id() else {
            return Ok(false);
        };
        self.db.recovery_acknowledged(vault_id).map_err(AppError::from)
    }

    fn password_at_launch(&self) -> bool {
        self.settings.password_at_launch
    }

    fn config_warnings(&self) -> &[String] {
        &self.settings.config_warnings
    }

    fn flag_reason(&self, node_id: &NodeId) -> Result<Option<FlagReason>, AppError> {
        Ok(self.flag_reasons.get(node_id).copied())
    }

    fn session_state(&self) -> Result<SessionState, AppError> {
        Ok(CoreState::bus_session_state(self))
    }

    fn thumbnail(&self, node_id: &NodeId) -> Result<Option<Vec<u8>>, AppError> {
        let reference = self.db.thumbnail_ref(*node_id)?;
        Ok(read_thumbnail(&self.settings.cache_dir, self.files.as_ref(), reference))
    }

    fn log_dir(&self) -> &std::path::Path {
        &self.settings.log_dir
    }
}

impl QuerySource for QueryContext {
    fn with_db<T>(
        &self,
        read: impl FnOnce(&db::Database) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let guard = self.db.lock().map_err(|_| AppError::PersistenceUnavailable)?;
        read(&guard)
    }

    fn operations(&self) -> &OperationRegistry {
        &self.operations
    }

    fn recovery_present(&self) -> u8 {
        self.recovery_present.load(Ordering::Relaxed)
    }

    fn recovery_acknowledged(&self) -> Result<bool, AppError> {
        let Some(vault_id) = self.vault_id() else {
            return Ok(false);
        };
        self.with_db(|db| db.recovery_acknowledged(vault_id).map_err(AppError::from))
    }

    fn password_at_launch(&self) -> bool {
        self.password_at_launch
    }

    fn config_warnings(&self) -> &[String] {
        &self.config_warnings
    }

    fn flag_reason(&self, node_id: &NodeId) -> Result<Option<FlagReason>, AppError> {
        let flags = self.flag_reasons.lock().map_err(|_| AppError::PersistenceUnavailable)?;
        Ok(flags.get(node_id).copied())
    }

    fn session_state(&self) -> Result<SessionState, AppError> {
        let state = self.session_state.lock().map_err(|_| AppError::PersistenceUnavailable)?;
        Ok(*state)
    }

    fn thumbnail(&self, node_id: &NodeId) -> Result<Option<Vec<u8>>, AppError> {
        let reference = self.with_db(|db| Ok(db.thumbnail_ref(*node_id)?))?;
        Ok(read_thumbnail(&self.cache_dir, self.files.as_ref(), reference))
    }

    fn log_dir(&self) -> &std::path::Path {
        &self.log_dir
    }
}

pub(super) fn read_thumbnail(
    cache_dir: &std::path::Path,
    files: &dyn LocalFiles,
    reference: Option<String>,
) -> Option<Vec<u8>> {
    let path = cache_dir.join(reference?);
    match files.read(&path) {
        Ok(bytes) => Some(bytes),
        Err(error) => {
            tracing::warn!(code = error.code(), "thumbnail cache entry could not be read");
            None
        }
    }
}
