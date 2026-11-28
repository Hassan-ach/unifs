use unifs_protocol::{
    AccountList, AccountSummary, AccountUsage, FileDetail, FolderListing, MediaSummary,
    NodeSummary, OperationList, Query, QueryResult, RecoveryStatusReport, SearchResults,
    SettingsSnapshot, StorageStatsReport,
};
use unifs_types::{AccountRecord, EncryptionMode, NodeId, NodeKind, StorageConfig};

use crate::error::AppError;
use crate::state::CoreState;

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

fn part_count(state: &CoreState, record: &unifs_types::NodeRecord) -> Result<u32, AppError> {
    if record.kind != NodeKind::File {
        return Ok(0);
    }
    let count = state.db.parts(record.node_id)?.len();
    u32::try_from(count).map_err(|_| AppError::InvalidErrorCode)
}

pub(crate) fn summary(state: &CoreState, row: &unifs_db::NodeRow) -> Result<NodeSummary, AppError> {
    let count = part_count(state, &row.record)?;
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

pub(crate) fn execute(state: &CoreState, query: &Query) -> Result<QueryResult, AppError> {
    match query {
        Query::ListFolder { parent_id } => list_folder(state, *parent_id),
        Query::GetFile { file_id } => get_file(state, *file_id),
        Query::Search { text, limit } => search(state, text, *limit),
        Query::ListAccounts => list_accounts(state),
        Query::GetStorageStats => storage_stats(state),
        Query::GetRecoveryStatus => Ok(QueryResult::RecoveryStatus(RecoveryStatusReport {
            copies_present: state.recovery_present,
            copies_total: 5,
        })),
        Query::GetSettings => settings(state),
        Query::GetOperations => {
            Ok(QueryResult::Operations(OperationList { operations: state.operations.operations() }))
        }
    }
}

fn list_folder(state: &CoreState, parent_id: NodeId) -> Result<QueryResult, AppError> {
    let parent = state.db.node(parent_id)?.ok_or(AppError::NodeNotFound)?;
    if parent.record.kind != NodeKind::Folder {
        return Err(AppError::Vfs(unifs_vfs::Error::ParentNotFolder));
    }
    if matches!(
        parent.record.status,
        unifs_types::NodeStatus::Deleting | unifs_types::NodeStatus::Pending
    ) {
        return Err(AppError::NodeNotFound);
    }
    let rows = state
        .db
        .children_of(parent_id)?
        .into_iter()
        .filter(|row| {
            !matches!(
                row.record.status,
                unifs_types::NodeStatus::Deleting | unifs_types::NodeStatus::Pending
            )
        })
        .collect::<Vec<_>>();
    let entries = rows.iter().map(|row| summary(state, row)).collect::<Result<Vec<_>, _>>()?;
    Ok(QueryResult::FolderListing(FolderListing { parent_id, entries }))
}

fn get_file(state: &CoreState, file_id: NodeId) -> Result<QueryResult, AppError> {
    let row = state.db.node(file_id)?.ok_or(AppError::FileNotFound)?;
    if row.record.kind != NodeKind::File {
        return Err(AppError::NodeNotFile);
    }
    if matches!(
        row.record.status,
        unifs_types::NodeStatus::Deleting | unifs_types::NodeStatus::Pending
    ) {
        return Err(AppError::FileNotFound);
    }
    let count = part_count(state, &row.record)?;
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
        flagged_reason: state.flag_reasons.get(&file_id).copied(),
        media,
    }))
}

fn search(state: &CoreState, text: &str, limit: Option<u32>) -> Result<QueryResult, AppError> {
    let limit = limit.unwrap_or(100);
    if limit == 0 || limit > 1000 {
        return Err(AppError::QueryLimit);
    }
    let hits = state.db.search(text, limit)?;
    let mut matches = Vec::with_capacity(hits.len());
    for hit in hits {
        if let Some(row) = state.db.node(hit.node_id)? {
            if !matches!(
                row.record.status,
                unifs_types::NodeStatus::Deleting | unifs_types::NodeStatus::Pending
            ) {
                matches.push(summary(state, &row)?);
            }
        }
    }
    Ok(QueryResult::SearchResults(SearchResults { text: text.to_owned(), matches }))
}

fn list_accounts(state: &CoreState) -> Result<QueryResult, AppError> {
    let accounts = state.db.accounts()?.iter().map(account_summary).collect();
    Ok(QueryResult::Accounts(AccountList { accounts }))
}

fn storage_stats(state: &CoreState) -> Result<QueryResult, AppError> {
    let records = state.db.accounts()?;
    let reservations = state.db.reservations()?;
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

fn settings(state: &CoreState) -> Result<QueryResult, AppError> {
    let config = state
        .db
        .storage_config()?
        .unwrap_or_else(|| StorageConfig::new_vault_default(EncryptionMode::Plain));
    Ok(QueryResult::Settings(SettingsSnapshot {
        encryption_default: config.encryption_default,
        password_at_launch: state.settings.password_at_launch,
    }))
}
