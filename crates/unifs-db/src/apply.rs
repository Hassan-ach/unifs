use std::collections::HashSet;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use unifs_types::{
    NodeKind, NodeRecordPatch, RequestId, Timestamp, ValidateShape, VaultOp, VaultRevision,
    THUMBNAIL_MAX_BYTES,
};

use crate::codec;
use crate::database::{
    insert_journal, read_journal_entry, read_local_revision, read_pending_ops,
    read_rotation_marker, read_storage_config, set_journal_state, write_local_revision,
    write_pending_ops, write_rotation_marker, write_storage_config,
};
use crate::error::Error;
use crate::model::{ApplyOutcome, JournalKind, JournalState, ThumbnailAsset};
use crate::records::{
    account_exists, account_part_count, delete_account, delete_node, delete_parts, insert_account,
    insert_node, insert_part, load_account, load_node, master_exists, move_node, update_account,
    update_node, update_thumbnail_ref,
};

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
    if journaled.revision != revision {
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
            if unifs_types::AccountRole::Master == record.role && master_exists(conn)? {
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
            if updated.role == unifs_types::AccountRole::Master
                && current.role != unifs_types::AccountRole::Master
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

pub(crate) fn thumb_ref_for(node_id: unifs_types::NodeId) -> String {
    format!("thumbs/{node_id}.thumb")
}

fn apply_node_created(
    conn: &Connection,
    record: &unifs_types::NodeRecord,
) -> Result<ApplyOutcome, Error> {
    if load_node(conn, record.node_id)?.is_some() {
        return Err(Error::node_exists());
    }
    match record.parent_id {
        None => {
            if record.kind != NodeKind::Folder {
                return Err(Error::root_not_folder());
            }
            if crate::records::root_node(conn)?.is_some() {
                return Err(Error::root_exists());
            }
        }
        Some(parent_id) => {
            let parent = load_node(conn, parent_id)?.ok_or_else(Error::parent_missing)?;
            if parent.record.kind != NodeKind::Folder {
                return Err(Error::parent_not_folder());
            }
        }
    }
    let thumb_ref = record.inline_thumbnail.as_ref().map(|_| thumb_ref_for(record.node_id));
    insert_node(conn, record, thumb_ref.as_deref())?;
    let thumbnail = record.inline_thumbnail.as_ref().map(|bytes| ThumbnailAsset {
        node_id: record.node_id,
        thumb_ref: thumb_ref_for(record.node_id),
        bytes: bytes.clone(),
    });
    Ok(ApplyOutcome { thumbnail })
}

fn apply_node_updated(
    conn: &Connection,
    node_id: unifs_types::NodeId,
    patch: &NodeRecordPatch,
) -> Result<ApplyOutcome, Error> {
    let current = load_node(conn, node_id)?.ok_or_else(Error::node_missing)?;
    let mut updated = current.record.clone();
    if let Some(value) = &patch.name {
        updated.name = value.clone();
    }
    if let Some(value) = patch.modified_at {
        updated.modified_at = value;
    }
    if let Some(value) = &patch.mime_type {
        updated.mime_type = value.clone();
    }
    if let Some(value) = patch.size_bytes {
        updated.size_bytes = value;
    }
    if let Some(value) = patch.stored_size_bytes {
        updated.stored_size_bytes = value;
    }
    if let Some(value) = patch.encryption_mode {
        updated.encryption_mode = value;
    }
    if let Some(value) = patch.key_version {
        updated.key_version = value;
    }
    if let Some(value) = &patch.provider_hash {
        updated.provider_hash = value.clone();
    }
    if let Some(value) = &patch.app_hash {
        updated.app_hash = value.clone();
    }
    if let Some(value) = patch.status {
        updated.status = value;
    }
    if let Some(value) = &patch.media_metadata {
        updated.media_metadata = value.clone();
    }
    updated.validate_shape().map_err(|_| Error::invalid_node())?;
    let mut thumb_ref = current.thumb_ref;
    let mut thumbnail = None;
    if let Some(value) = &patch.inline_thumbnail {
        match value {
            None => thumb_ref = None,
            Some(bytes) => {
                if bytes.len() > THUMBNAIL_MAX_BYTES {
                    return Err(Error::thumbnail_too_large());
                }
                let reference = thumb_ref_for(node_id);
                thumb_ref = Some(reference.clone());
                thumbnail =
                    Some(ThumbnailAsset { node_id, thumb_ref: reference, bytes: bytes.clone() });
            }
        }
    }
    update_node(conn, &updated, thumb_ref.as_deref())?;
    Ok(ApplyOutcome { thumbnail })
}

fn apply_node_moved(
    conn: &Connection,
    node_id: unifs_types::NodeId,
    new_parent_id: unifs_types::NodeId,
) -> Result<ApplyOutcome, Error> {
    let current = load_node(conn, node_id)?.ok_or_else(Error::node_missing)?;
    if current.record.parent_id.is_none() {
        return Err(Error::root_move());
    }
    let parent = load_node(conn, new_parent_id)?.ok_or_else(Error::parent_missing)?;
    if parent.record.kind != NodeKind::Folder {
        return Err(Error::parent_not_folder());
    }
    let mut cursor = Some(new_parent_id);
    let mut seen = HashSet::new();
    while let Some(id) = cursor {
        if id == node_id {
            return Err(Error::cycle());
        }
        if !seen.insert(id) {
            return Err(Error::cycle());
        }
        let node = load_node(conn, id)?.ok_or_else(Error::node_missing)?;
        cursor = node.record.parent_id;
    }
    move_node(conn, node_id, new_parent_id)?;
    Ok(ApplyOutcome { thumbnail: None })
}

fn apply_node_deleted(
    conn: &Connection,
    node_id: unifs_types::NodeId,
) -> Result<ApplyOutcome, Error> {
    let Some(node) = load_node(conn, node_id)? else {
        return Ok(ApplyOutcome { thumbnail: None });
    };
    if node.record.parent_id.is_none() {
        return Err(Error::root_delete());
    }
    delete_node(conn, node_id)?;
    Ok(ApplyOutcome { thumbnail: None })
}

pub(crate) fn validate_parts(
    conn: &Connection,
    file_id: unifs_types::NodeId,
    parts: &[unifs_types::PartRecord],
) -> Result<(), Error> {
    let file = load_node(conn, file_id)?.ok_or_else(Error::node_missing)?;
    if file.record.kind != NodeKind::File {
        return Err(Error::not_a_file());
    }
    let mut expected_offset = 0u64;
    for (index, part) in parts.iter().enumerate() {
        if part.file_id != file_id {
            return Err(Error::parts_shape());
        }
        let expected_index = u32::try_from(index).map_err(|_| Error::parts_shape())?;
        if part.part_index.0 != expected_index || part.byte_offset != expected_offset {
            return Err(Error::parts_shape());
        }
        expected_offset =
            expected_offset.checked_add(part.byte_length).ok_or_else(Error::parts_shape)?;
        if !account_exists(conn, part.account_id)? {
            return Err(Error::account_missing());
        }
    }
    if let Some(stored_size) = file.record.stored_size_bytes {
        if expected_offset != stored_size {
            return Err(Error::parts_shape());
        }
    }
    Ok(())
}

fn apply_parts_set(
    conn: &Connection,
    file_id: unifs_types::NodeId,
    parts: &[unifs_types::PartRecord],
) -> Result<ApplyOutcome, Error> {
    validate_parts(conn, file_id, parts)?;
    delete_parts(conn, file_id)?;
    for part in parts {
        insert_part(conn, part)?;
    }
    Ok(ApplyOutcome { thumbnail: None })
}

fn apply_thumbnail_set(
    conn: &Connection,
    node_id: unifs_types::NodeId,
    inline_thumbnail: Option<&[u8]>,
) -> Result<ApplyOutcome, Error> {
    if load_node(conn, node_id)?.is_none() {
        return Err(Error::node_missing());
    }
    let Some(bytes) = inline_thumbnail else {
        update_thumbnail_ref(conn, node_id, None)?;
        return Ok(ApplyOutcome { thumbnail: None });
    };
    if bytes.len() > THUMBNAIL_MAX_BYTES {
        return Err(Error::thumbnail_too_large());
    }
    let reference = thumb_ref_for(node_id);
    update_thumbnail_ref(conn, node_id, Some(&reference))?;
    Ok(ApplyOutcome {
        thumbnail: Some(ThumbnailAsset { node_id, thumb_ref: reference, bytes: bytes.to_vec() }),
    })
}
