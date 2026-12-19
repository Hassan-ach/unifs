use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use types::{RequestId, Timestamp, ValidateShape, VaultOp, VaultRevision, THUMBNAIL_MAX_BYTES};

use crate::codec;
use crate::database::{
    insert_journal, read_journal_entry, read_local_revision, read_pending_ops,
    read_rotation_marker, read_storage_config, set_journal_state, write_local_revision,
    write_pending_ops, write_rotation_marker, write_storage_config,
};
use crate::error::Error;
use crate::model::{ApplyOutcome, JournalKind, JournalState};
use crate::records::{
    account_part_count, delete_account, insert_account, load_account, master_exists, update_account,
};

mod nodes;
mod parts;

pub(crate) use nodes::{
    apply_node_created, apply_node_deleted, apply_node_moved, apply_node_updated, thumb_ref_for,
};
pub(crate) use parts::{apply_parts_set, apply_thumbnail_set, validate_parts};

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct JournaledOp {
    pub revision: VaultRevision,
    pub op: VaultOp,
}

fn check_thumbnail_bounds(op: &VaultOp) -> Result<(), Error> {
    let oversized = match op {
        VaultOp::ThumbnailSet { inline_thumbnail: Some(bytes), .. } => {
            bytes.len() > THUMBNAIL_MAX_BYTES
        }
        VaultOp::NodeCreated { record } => {
            record.inline_thumbnail.as_ref().is_some_and(|bytes| bytes.len() > THUMBNAIL_MAX_BYTES)
        }
        VaultOp::NodeUpdated { patch, .. } => patch
            .inline_thumbnail
            .as_ref()
            .and_then(|value| value.as_ref())
            .is_some_and(|bytes| bytes.len() > THUMBNAIL_MAX_BYTES),
        _ => false,
    };
    if oversized {
        return Err(Error::thumbnail_too_large());
    }
    Ok(())
}

pub(crate) fn insert_guarded_entry(
    conn: &Connection,
    operation_id: RequestId,
    revision: VaultRevision,
    op: &VaultOp,
    at: Timestamp,
) -> Result<(), Error> {
    check_thumbnail_bounds(op)?;
    if read_journal_entry(conn, operation_id)?.is_some() {
        return Err(Error::journal_exists());
    }
    let payload = codec::encode(&JournaledOp { revision, op: op.clone() })?;
    insert_journal(conn, operation_id, JournalKind::VaultApply, JournalState::Pending, &payload, at)
}

pub(crate) fn apply_guarded(
    conn: &Connection,
    revision: VaultRevision,
    op: &VaultOp,
    operation_id: RequestId,
    at: Timestamp,
) -> Result<ApplyOutcome, Error> {
    check_thumbnail_bounds(op)?;
    let entry = read_journal_entry(conn, operation_id)?.ok_or_else(Error::journal_missing)?;
    if entry.kind != JournalKind::VaultApply {
        return Err(Error::journal_kind());
    }
    if entry.state != JournalState::Pending {
        return Err(Error::journal_not_pending());
    }
    let journaled: JournaledOp = codec::decode(&entry.payload)?;
    if journaled.revision != revision || journaled.op != codec::roundtrip(op)? {
        return Err(Error::journal_payload());
    }
    let outcome = apply_projection(conn, revision, op, at)?;
    set_journal_state(conn, operation_id, JournalState::Applied, at)?;
    Ok(outcome)
}

pub(crate) fn apply_projection(
    conn: &Connection,
    revision: VaultRevision,
    op: &VaultOp,
    at: Timestamp,
) -> Result<ApplyOutcome, Error> {
    check_thumbnail_bounds(op)?;
    op.validate_shape().map_err(|_| Error::invalid_op())?;
    let current = read_local_revision(conn)?;
    if revision < current {
        return Err(Error::revision_regression());
    }
    let outcome = match op {
        VaultOp::AccountAdded { record } => {
            if load_account(conn, record.account_id)?.is_some() {
                return Err(Error::account_exists());
            }
            if types::AccountRole::Master == record.role && master_exists(conn)? {
                return Err(Error::master_exists());
            }
            insert_account(conn, record)?;
            ApplyOutcome { thumbnail: None }
        }
        VaultOp::AccountUpdated { account_id, patch } => {
            let current = load_account(conn, *account_id)?.ok_or_else(Error::account_missing)?;
            let mut updated = current.clone();
            if let Some(value) = &patch.display_identifier {
                updated.display_identifier = value.clone();
            }
            if let Some(value) = patch.status {
                updated.status = value;
            }
            if let Some(value) = patch.role {
                updated.role = value;
            }
            if let Some(value) = patch.total_capacity_bytes {
                updated.total_capacity_bytes = value;
            }
            if let Some(value) = patch.used_capacity_bytes {
                updated.used_capacity_bytes = value;
            }
            if let Some(value) = &patch.provider_references {
                updated.provider_references = value.clone();
            }
            updated.validate_shape().map_err(|_| Error::invalid_op())?;
            if updated.role == types::AccountRole::Master
                && current.role != types::AccountRole::Master
                && master_exists(conn)?
            {
                return Err(Error::master_exists());
            }
            update_account(conn, &updated)?;
            ApplyOutcome { thumbnail: None }
        }
        VaultOp::AccountRemoved { account_id } => {
            if account_part_count(conn, *account_id)? > 0 {
                return Err(Error::account_in_use());
            }
            delete_account(conn, *account_id)?;
            ApplyOutcome { thumbnail: None }
        }
        VaultOp::NodeCreated { record } => apply_node_created(conn, record)?,
        VaultOp::NodeUpdated { node_id, patch } => apply_node_updated(conn, *node_id, patch)?,
        VaultOp::NodeMoved { node_id, new_parent_id } => {
            apply_node_moved(conn, *node_id, *new_parent_id)?
        }
        VaultOp::NodeDeleted { node_id } => apply_node_deleted(conn, *node_id)?,
        VaultOp::PartsSet { file_id, parts } => apply_parts_set(conn, *file_id, parts)?,
        VaultOp::ThumbnailSet { node_id, inline_thumbnail } => {
            apply_thumbnail_set(conn, *node_id, inline_thumbnail.as_deref())?
        }
        VaultOp::ConfigChanged { patch } => {
            let mut config = read_storage_config(conn)?.ok_or_else(Error::uninitialized)?;
            if let Some(version) = patch.vault_format_version {
                if version.0 < config.vault_format_version.0 {
                    return Err(Error::config_unsupported());
                }
                config.vault_format_version = version;
            }
            if let Some(value) = patch.encryption_default {
                config.encryption_default = value;
            }
            if let Some(value) = patch.container_segment_size_bytes {
                config.container_segment_size_bytes = value;
            }
            config.validate_shape().map_err(|_| Error::config_unsupported())?;
            write_storage_config(conn, &config)?;
            ApplyOutcome { thumbnail: None }
        }
        VaultOp::PendingOpSet { summary } => {
            let mut pending = read_pending_ops(conn)?;
            pending.retain(|existing| existing.op_id != summary.op_id);
            pending.push(summary.clone());
            pending.sort_by(|left, right| left.op_id.as_bytes().cmp(right.op_id.as_bytes()));
            write_pending_ops(conn, &pending)?;
            ApplyOutcome { thumbnail: None }
        }
        VaultOp::PendingOpCleared { op_id } => {
            let mut pending = read_pending_ops(conn)?;
            pending.retain(|existing| existing.op_id != *op_id);
            write_pending_ops(conn, &pending)?;
            ApplyOutcome { thumbnail: None }
        }
        VaultOp::RotationStarted { scope, device_id } => {
            if read_rotation_marker(conn)?.is_some() {
                return Err(Error::rotation_open());
            }
            let marker = crate::model::RotationMarker {
                scope: *scope,
                device_id: *device_id,
                started_at: at,
            };
            write_rotation_marker(conn, Some(&marker))?;
            ApplyOutcome { thumbnail: None }
        }
        VaultOp::RotationFinished { scope } => {
            let marker = read_rotation_marker(conn)?.ok_or_else(Error::rotation_missing)?;
            if marker.scope != *scope {
                return Err(Error::rotation_missing());
            }
            write_rotation_marker(conn, None)?;
            ApplyOutcome { thumbnail: None }
        }
    };
    if revision > current {
        write_local_revision(conn, revision)?;
    }
    Ok(outcome)
}
