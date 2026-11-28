use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use unifs_protocol::{
    AccountList, AccountSummary, AccountUsage, FileDetail, FlagReason, FolderListing, MediaSummary,
    NodeSummary, OperationList, Query, QueryResult, RecoveryStatusReport, SearchResults,
    SessionState, SessionStateReport, SettingsSnapshot, StorageStatsReport, Thumbnail,
};
use unifs_types::{AccountRecord, EncryptionMode, NodeId, NodeKind, StorageConfig};

use crate::error::AppError;
use crate::ops::OperationRegistry;
use crate::ports::LocalFiles;
use crate::state::CoreState;

pub(crate) struct QueryContext {
    pub(crate) db: Arc<Mutex<unifs_db::Database>>,
    pub(crate) operations: Arc<OperationRegistry>,
    pub(crate) recovery_present: Arc<AtomicU8>,
    pub(crate) password_at_launch: bool,
    pub(crate) flag_reasons: Mutex<BTreeMap<NodeId, FlagReason>>,
    pub(crate) vault_id: Mutex<Option<unifs_types::VaultId>>,
    pub(crate) session_state: Mutex<SessionState>,
    pub(crate) cache_dir: std::path::PathBuf,
    pub(crate) files: Arc<dyn LocalFiles>,
}

impl QueryContext {
    pub(crate) fn new(
        db: Arc<Mutex<unifs_db::Database>>,
        operations: Arc<OperationRegistry>,
        password_at_launch: bool,
        recovery_present: Arc<AtomicU8>,
        cache_dir: std::path::PathBuf,
        files: Arc<dyn LocalFiles>,
    ) -> Self {
        Self {
            db,
            operations,
            recovery_present,
            password_at_launch,
            flag_reasons: Mutex::new(BTreeMap::new()),
            vault_id: Mutex::new(None),
            session_state: Mutex::new(SessionState::NoVault),
            cache_dir,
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

    pub(crate) fn vault_id(&self) -> Option<unifs_types::VaultId> {
        self.vault_id.lock().ok().and_then(|vault_id| *vault_id)
    }
}

pub(crate) trait QuerySource {
    fn with_db<T>(
        &self,
        read: impl FnOnce(&unifs_db::Database) -> Result<T, AppError>,
    ) -> Result<T, AppError>;

    fn operations(&self) -> &OperationRegistry;

    fn recovery_present(&self) -> u8;

    fn password_at_launch(&self) -> bool;

    fn flag_reason(&self, node_id: &NodeId) -> Result<Option<FlagReason>, AppError>;

    fn session_state(&self) -> Result<SessionState, AppError>;

    fn thumbnail(&self, node_id: &NodeId) -> Result<Option<Vec<u8>>, AppError>;
}

impl QuerySource for CoreState {
    fn with_db<T>(
        &self,
        read: impl FnOnce(&unifs_db::Database) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        read(&self.db)
    }

    fn operations(&self) -> &OperationRegistry {
        &self.operations
    }

    fn recovery_present(&self) -> u8 {
        self.recovery_present
    }

    fn password_at_launch(&self) -> bool {
        self.settings.password_at_launch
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
}

impl QuerySource for QueryContext {
    fn with_db<T>(
        &self,
        read: impl FnOnce(&unifs_db::Database) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let guard = self.db.lock().map_err(|_| AppError::InvalidErrorCode)?;
        read(&guard)
    }

    fn operations(&self) -> &OperationRegistry {
        &self.operations
    }

    fn recovery_present(&self) -> u8 {
        self.recovery_present.load(Ordering::Relaxed)
    }

    fn password_at_launch(&self) -> bool {
        self.password_at_launch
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
}

fn node_summary(row: &unifs_db::NodeRow, part_count: u32) -> NodeSummary {
    let record = &row.record;
    NodeSummary {
        node_id: record.node_id,
        parent_id: record.parent_id,
        kind: record.kind,
        name: record.name.clone(),
        size_bytes: record.size_bytes,
        stored_size_bytes: record.stored_size_bytes,
        encryption_mode: Some(record.encryption_mode),
        status: record.status,
        part_count,
        has_thumbnail: row.thumb_ref.is_some(),
    }
}

fn part_count<S: QuerySource>(
    source: &S,
    record: &unifs_types::NodeRecord,
) -> Result<u32, AppError> {
    if record.kind != NodeKind::File {
        return Ok(0);
    }
    let count = source.with_db(|db| Ok(db.parts(record.node_id)?))?.len();
    u32::try_from(count).map_err(|_| AppError::InvalidErrorCode)
}

pub(crate) fn summary<S: QuerySource>(
    source: &S,
    row: &unifs_db::NodeRow,
) -> Result<NodeSummary, AppError> {
    let count = part_count(source, &row.record)?;
    Ok(node_summary(row, count))
}

fn account_summary(record: &AccountRecord) -> AccountSummary {
    AccountSummary {
        account_id: record.account_id,
        provider: record.provider,
        display_identifier: record.display_identifier.clone(),
        status: record.status,
        role: record.role,
        total_capacity_bytes: record.total_capacity_bytes,
        used_capacity_bytes: record.used_capacity_bytes,
    }
}

pub(crate) fn execute<S: QuerySource>(source: &S, query: &Query) -> Result<QueryResult, AppError> {
    match query {
        Query::ListFolder { parent_id } => list_folder(source, *parent_id),
        Query::GetFile { file_id } => get_file(source, *file_id),
        Query::Search { text, limit } => search(source, text, *limit),
        Query::ListAccounts => list_accounts(source),
        Query::GetStorageStats => storage_stats(source),
        Query::GetRecoveryStatus => Ok(QueryResult::RecoveryStatus(RecoveryStatusReport {
            copies_present: source.recovery_present(),
            copies_total: 5,
        })),
        Query::GetSettings => settings(source),
        Query::GetOperations => Ok(QueryResult::Operations(OperationList {
            operations: source.operations().operations(),
        })),
        Query::GetSessionState => {
            Ok(QueryResult::SessionState(SessionStateReport { state: source.session_state()? }))
        }
        Query::GetThumbnail { node_id } => thumbnail(source, *node_id),
    }
}

fn read_thumbnail(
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

fn thumbnail<S: QuerySource>(source: &S, node_id: NodeId) -> Result<QueryResult, AppError> {
    let row = source.with_db(|db| Ok(db.node(node_id)?))?.ok_or(AppError::NodeNotFound)?;
    if row.record.kind != NodeKind::File {
        return Err(AppError::NodeNotFile);
    }
    if matches!(
        row.record.status,
        unifs_types::NodeStatus::Deleting | unifs_types::NodeStatus::Pending
    ) {
        return Err(AppError::NodeNotFound);
    }
    Ok(QueryResult::Thumbnail(Thumbnail { node_id, image: source.thumbnail(&node_id)? }))
}

fn list_folder<S: QuerySource>(source: &S, parent_id: NodeId) -> Result<QueryResult, AppError> {
    let parent = source.with_db(|db| Ok(db.node(parent_id)?))?.ok_or(AppError::NodeNotFound)?;
    if parent.record.kind != NodeKind::Folder {
        return Err(AppError::Vfs(unifs_vfs::Error::ParentNotFolder));
    }
    if matches!(
        parent.record.status,
        unifs_types::NodeStatus::Deleting | unifs_types::NodeStatus::Pending
    ) {
        return Err(AppError::NodeNotFound);
    }
    let rows = source
        .with_db(|db| Ok(db.children_of(parent_id)?))?
        .into_iter()
        .filter(|row| {
            !matches!(
                row.record.status,
                unifs_types::NodeStatus::Deleting | unifs_types::NodeStatus::Pending
            )
        })
        .collect::<Vec<_>>();
    let entries = rows.iter().map(|row| summary(source, row)).collect::<Result<Vec<_>, _>>()?;
    Ok(QueryResult::FolderListing(FolderListing { parent_id, entries }))
}

fn get_file<S: QuerySource>(source: &S, file_id: NodeId) -> Result<QueryResult, AppError> {
    let row = source.with_db(|db| Ok(db.node(file_id)?))?.ok_or(AppError::FileNotFound)?;
    if row.record.kind != NodeKind::File {
        return Err(AppError::NodeNotFile);
    }
    if matches!(
        row.record.status,
        unifs_types::NodeStatus::Deleting | unifs_types::NodeStatus::Pending
    ) {
        return Err(AppError::FileNotFound);
    }
    let count = part_count(source, &row.record)?;
    let node = node_summary(&row, count);
    let media = row.record.media_metadata.as_ref().map(|media| MediaSummary {
        width_pixels: media.width_pixels,
        height_pixels: media.height_pixels,
        duration_ms: media.duration_ms,
    });
    Ok(QueryResult::File(FileDetail {
        node,
        mime_type: row.record.mime_type.clone(),
        key_version: Some(row.record.key_version),
        provider_hash: row.record.provider_hash.clone(),
        app_hash: row.record.app_hash.clone(),
        flagged_reason: source.flag_reason(&file_id)?,
        media,
    }))
}

fn search<S: QuerySource>(
    source: &S,
    text: &str,
    limit: Option<u32>,
) -> Result<QueryResult, AppError> {
    let limit = limit.unwrap_or(100);
    if limit == 0 || limit > 1000 {
        return Err(AppError::QueryLimit);
    }
    let hits = source.with_db(|db| Ok(db.search(text, limit)?))?;
    let mut matches = Vec::with_capacity(hits.len());
    for hit in hits {
        if let Some(row) = source.with_db(|db| Ok(db.node(hit.node_id)?))? {
            if !matches!(
                row.record.status,
                unifs_types::NodeStatus::Deleting | unifs_types::NodeStatus::Pending
            ) {
                matches.push(summary(source, &row)?);
            }
        }
    }
    Ok(QueryResult::SearchResults(SearchResults { text: text.to_owned(), matches }))
}

fn list_accounts<S: QuerySource>(source: &S) -> Result<QueryResult, AppError> {
    let accounts = source.with_db(|db| Ok(db.accounts()?))?.iter().map(account_summary).collect();
    Ok(QueryResult::Accounts(AccountList { accounts }))
}

fn storage_stats<S: QuerySource>(source: &S) -> Result<QueryResult, AppError> {
    let records = source.with_db(|db| Ok(db.accounts()?))?;
    let reservations = source.with_db(|db| Ok(db.reservations()?))?;
    let mut total_capacity_bytes = 0u64;
    let mut used_capacity_bytes = 0u64;
    let mut accounts = Vec::with_capacity(records.len());
    for record in &records {
        let reserved = reservations
            .iter()
            .filter(|reservation| reservation.account_id == record.account_id)
            .fold(0u64, |sum, reservation| sum.saturating_add(reservation.reserved_bytes));
        let used = record.used_capacity_bytes.unwrap_or(0);
        total_capacity_bytes = record
            .total_capacity_bytes
            .map(|total| total_capacity_bytes.saturating_add(total))
            .unwrap_or(total_capacity_bytes);
        used_capacity_bytes = used_capacity_bytes.saturating_add(used);
        accounts.push(AccountUsage {
            account_id: record.account_id,
            total_capacity_bytes: record.total_capacity_bytes,
            used_capacity_bytes: used,
            reserved_bytes: reserved,
        });
    }
    Ok(QueryResult::StorageStats(StorageStatsReport {
        total_capacity_bytes,
        used_capacity_bytes,
        available_bytes: total_capacity_bytes.saturating_sub(used_capacity_bytes),
        accounts,
    }))
}

fn settings<S: QuerySource>(source: &S) -> Result<QueryResult, AppError> {
    let config = source
        .with_db(|db| Ok(db.storage_config()?))?
        .unwrap_or_else(|| StorageConfig::new_vault_default(EncryptionMode::Plain));
    Ok(QueryResult::Settings(SettingsSnapshot {
        encryption_default: config.encryption_default,
        password_at_launch: source.password_at_launch(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicU8;

    #[test]
    fn a_poisoned_query_lock_is_an_error_not_empty_state() {
        let context = QueryContext::new(
            Arc::new(Mutex::new(unifs_db::Database::open_in_memory().expect("db"))),
            Arc::new(OperationRegistry::new()),
            false,
            Arc::new(AtomicU8::new(0)),
            PathBuf::new(),
            Arc::new(crate::ports::SystemFiles),
        );
        let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = context.session_state.lock().expect("lock");
            panic!("poison the query lock");
        }));
        assert!(poisoned.is_err());
        assert!(context.session_state.is_poisoned());
        assert_eq!(
            context.session_state().expect_err("poisoned lock must fail").code(),
            "app.database.unavailable"
        );
    }
}
