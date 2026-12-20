#[cfg(test)]
use crate::ops::OperationRegistry;
#[cfg(test)]
use std::sync::{Arc, Mutex};

use protocol::{
    AccountList, AccountSummary, AccountUsage, FileDetail, FolderListing, JournalEntrySummary,
    JournalKind, JournalList, JournalState, MediaSummary, NodeSummary, OperationList,
    OperationListDetailed, Query, QueryResult, RecoveryStatusReport, ResolvedPath, SearchResults,
    SessionStateReport, SettingsSnapshot, StorageStatsReport, Thumbnail,
};
use types::{AccountRecord, EncryptionMode, NodeId, NodeKind, StorageConfig};

use crate::error::AppError;
use crate::journal_codec;
use storage::JournalRecord;
use vfs::Error;

use uuid::Uuid;

mod logs;
mod source;

pub(crate) use source::{QueryContext, QuerySource};

fn node_summary(row: &db::NodeRow, part_count: u32) -> NodeSummary {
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

fn part_count<S: QuerySource>(source: &S, record: &types::NodeRecord) -> Result<u32, AppError> {
    if record.kind != NodeKind::File {
        return Ok(0);
    }
    let count = source.with_db(|db| Ok(db.parts(record.node_id)?))?.len();
    u32::try_from(count).map_err(|_| AppError::InvalidErrorCode)
}

pub(crate) fn summary<S: QuerySource>(
    source: &S,
    row: &db::NodeRow,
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
        Query::ResolvePath { path } => resolve_path(source, path),
        Query::Search { text, limit } => search(source, text, *limit),
        Query::ListAccounts => list_accounts(source),
        Query::GetStorageStats => storage_stats(source),
        Query::GetRecoveryStatus => Ok(QueryResult::RecoveryStatus(RecoveryStatusReport {
            copies_present: source.recovery_present(),
            copies_total: 5,
            acknowledged: source.recovery_acknowledged()?,
        })),
        Query::GetSettings => settings(source),
        Query::GetOperations => Ok(QueryResult::Operations(OperationList {
            operations: source.operations().operations(),
        })),
        Query::GetSessionState => {
            Ok(QueryResult::SessionState(SessionStateReport { state: source.session_state()? }))
        }
        Query::GetThumbnail { node_id } => thumbnail(source, *node_id),
        Query::ListOperationsDetailed => operations_detailed(source),
        Query::ListJournal { limit, kind, state } => list_journal(source, *limit, *kind, *state),
        Query::GetLogs { limit, level, contains } => {
            logs::get_logs(source, *limit, *level, contains.as_deref())
        }
    }
}

fn thumbnail<S: QuerySource>(source: &S, node_id: NodeId) -> Result<QueryResult, AppError> {
    let row = source.with_db(|db| Ok(db.node(node_id)?))?.ok_or(AppError::NodeNotFound)?;
    if row.record.kind != NodeKind::File {
        return Err(AppError::NodeNotFile);
    }
    if matches!(row.record.status, types::NodeStatus::Deleting | types::NodeStatus::Pending) {
        return Err(AppError::NodeNotFound);
    }
    Ok(QueryResult::Thumbnail(Thumbnail { node_id, image: source.thumbnail(&node_id)? }))
}

fn list_folder<S: QuerySource>(source: &S, parent_id: NodeId) -> Result<QueryResult, AppError> {
    let parent = source.with_db(|db| Ok(db.node(parent_id)?))?.ok_or(AppError::NodeNotFound)?;
    if parent.record.kind != NodeKind::Folder {
        return Err(AppError::Vfs(Error::ParentNotFolder));
    }
    if matches!(parent.record.status, types::NodeStatus::Deleting | types::NodeStatus::Pending) {
        return Err(AppError::NodeNotFound);
    }
    let rows = source
        .with_db(|db| Ok(db.children_of(parent_id)?))?
        .into_iter()
        .filter(|row| {
            !matches!(row.record.status, types::NodeStatus::Deleting | types::NodeStatus::Pending)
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
    if matches!(row.record.status, types::NodeStatus::Deleting | types::NodeStatus::Pending) {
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

fn resolve_path<S: QuerySource>(source: &S, path: &[String]) -> Result<QueryResult, AppError> {
    let mut current_id = NodeId::from_uuid(Uuid::nil());
    for segment in path {
        let parent =
            source.with_db(|db| Ok(db.node(current_id)?))?.ok_or(AppError::NodeNotFound)?;
        if parent.record.kind != NodeKind::Folder {
            return Err(AppError::Vfs(Error::ParentNotFolder));
        }
        if matches!(parent.record.status, types::NodeStatus::Deleting | types::NodeStatus::Pending)
        {
            return Err(AppError::NodeNotFound);
        }
        let children = source.with_db(|db| Ok(db.children_of(current_id)?))?;
        let found = children.iter().find(|row| {
            row.record.name == *segment
                && !matches!(
                    row.record.status,
                    types::NodeStatus::Deleting | types::NodeStatus::Pending
                )
        });
        let Some(child) = found else {
            return Err(AppError::NodeNotFound);
        };
        current_id = child.record.node_id;
    }
    Ok(QueryResult::ResolvedPath(ResolvedPath { node_id: current_id }))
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
                types::NodeStatus::Deleting | types::NodeStatus::Pending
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
    let stored = source.with_db(|db| Ok(db.stored_bytes_by_account()?))?;
    let mut total_capacity_bytes = 0u64;
    let mut used_capacity_bytes = 0u64;
    let mut accounts = Vec::with_capacity(records.len());
    for record in &records {
        let reserved = reservations
            .iter()
            .filter(|reservation| reservation.account_id == record.account_id)
            .fold(0u64, |sum, reservation| sum.saturating_add(reservation.reserved_bytes));
        let used = stored.get(&record.account_id).copied().unwrap_or(0);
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
        warnings: source.config_warnings().to_vec(),
    }))
}

fn operations_detailed<S: QuerySource>(source: &S) -> Result<QueryResult, AppError> {
    let operations = source.operations_detailed();
    Ok(QueryResult::OperationsDetailed(OperationListDetailed { operations }))
}

fn list_journal<S: QuerySource>(
    source: &S,
    limit: Option<u32>,
    kind: Option<JournalKind>,
    state: Option<JournalState>,
) -> Result<QueryResult, AppError> {
    let limit = limit.unwrap_or(10);
    if limit == 0 || limit > 1000 {
        return Err(AppError::QueryLimit);
    }
    let entries = source.with_db(|db| {
        Ok(db.journal_entries_filtered(
            kind.map(db_journal_kind),
            state.map(db_journal_state),
            limit,
        )?)
    })?;
    Ok(QueryResult::Journal(JournalList {
        entries: entries.into_iter().map(journal_summary).collect(),
    }))
}

fn journal_summary(entry: db::JournalEntry) -> JournalEntrySummary {
    JournalEntrySummary {
        operation_id: entry.operation_id,
        kind: protocol_journal_kind(entry.kind),
        state: protocol_journal_state(entry.state),
        created_at: entry.created_at,
        updated_at: entry.updated_at,
        payload_state: payload_state(entry.kind, &entry.payload),
        payload_bytes: u32::try_from(entry.payload.len()).unwrap_or(u32::MAX),
    }
}

fn payload_state(kind: db::JournalKind, payload: &[u8]) -> Option<String> {
    if !matches!(
        kind,
        db::JournalKind::Upload | db::JournalKind::Delete | db::JournalKind::Migration
    ) {
        return None;
    }
    let record = journal_codec::decode(payload).ok()?;
    let state = match record {
        JournalRecord::Upload(journal) => journal.state.token(),
        JournalRecord::Download(journal) => journal.state.token(),
        JournalRecord::Delete(journal) => journal.state.token(),
        JournalRecord::Relocation(journal) => journal.state.token(),
    };
    Some(state.to_owned())
}

fn db_journal_kind(kind: JournalKind) -> db::JournalKind {
    match kind {
        JournalKind::VaultApply => db::JournalKind::VaultApply,
        JournalKind::Rebuild => db::JournalKind::Rebuild,
        JournalKind::Upload => db::JournalKind::Upload,
        JournalKind::Delete => db::JournalKind::Delete,
        JournalKind::Migration => db::JournalKind::Migration,
        JournalKind::PasswordChange => db::JournalKind::PasswordChange,
        JournalKind::VaultKeyRotation => db::JournalKind::VaultKeyRotation,
        JournalKind::RecoverySetReplacement => db::JournalKind::RecoverySetReplacement,
        JournalKind::MasterAccountMove => db::JournalKind::MasterAccountMove,
    }
}

fn protocol_journal_kind(kind: db::JournalKind) -> JournalKind {
    match kind {
        db::JournalKind::VaultApply => JournalKind::VaultApply,
        db::JournalKind::Rebuild => JournalKind::Rebuild,
        db::JournalKind::Upload => JournalKind::Upload,
        db::JournalKind::Delete => JournalKind::Delete,
        db::JournalKind::Migration => JournalKind::Migration,
        db::JournalKind::PasswordChange => JournalKind::PasswordChange,
        db::JournalKind::VaultKeyRotation => JournalKind::VaultKeyRotation,
        db::JournalKind::RecoverySetReplacement => JournalKind::RecoverySetReplacement,
        db::JournalKind::MasterAccountMove => JournalKind::MasterAccountMove,
    }
}

fn db_journal_state(state: JournalState) -> db::JournalState {
    match state {
        JournalState::Pending => db::JournalState::Pending,
        JournalState::Applied => db::JournalState::Applied,
        JournalState::Failed => db::JournalState::Failed,
    }
}

fn protocol_journal_state(state: db::JournalState) -> JournalState {
    match state {
        db::JournalState::Pending => JournalState::Pending,
        db::JournalState::Applied => JournalState::Applied,
        db::JournalState::Failed => JournalState::Failed,
    }
}

#[cfg(test)]
mod tests;
