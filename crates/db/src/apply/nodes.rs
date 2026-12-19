use std::collections::HashSet;

use rusqlite::Connection;
use types::{NodeKind, NodeRecordPatch, ValidateShape, THUMBNAIL_MAX_BYTES};

use crate::error::Error;
use crate::model::{ApplyOutcome, ThumbnailAsset};
use crate::records::{delete_node, insert_node, load_node, move_node, update_node};

pub(crate) fn thumb_ref_for(node_id: types::NodeId) -> String {
    format!("thumbs/{node_id}.thumb")
}

pub(crate) fn apply_node_created(
    conn: &Connection,
    record: &types::NodeRecord,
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
    Ok(ApplyOutcome { thumbnail, ..Default::default() })
}

pub(crate) fn apply_node_updated(
    conn: &Connection,
    node_id: types::NodeId,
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
    let mut removed_thumbnail = None;
    if let Some(value) = &patch.inline_thumbnail {
        match value {
            None => removed_thumbnail = thumb_ref.take(),
            Some(bytes) => {
                if bytes.len() > THUMBNAIL_MAX_BYTES {
                    return Err(Error::thumbnail_too_large());
                }
                let reference = thumb_ref_for(node_id);
                let previous = thumb_ref.replace(reference.clone());
                if previous.as_deref() != Some(reference.as_str()) {
                    removed_thumbnail = previous;
                }
                thumbnail =
                    Some(ThumbnailAsset { node_id, thumb_ref: reference, bytes: bytes.clone() });
            }
        }
    }
    update_node(conn, &updated, thumb_ref.as_deref())?;
    Ok(ApplyOutcome { thumbnail, removed_thumbnail })
}

pub(crate) fn apply_node_moved(
    conn: &Connection,
    node_id: types::NodeId,
    new_parent_id: types::NodeId,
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
    Ok(ApplyOutcome::default())
}

pub(crate) fn apply_node_deleted(
    conn: &Connection,
    node_id: types::NodeId,
) -> Result<ApplyOutcome, Error> {
    let Some(node) = load_node(conn, node_id)? else {
        return Ok(ApplyOutcome::default());
    };
    if node.record.parent_id.is_none() {
        return Err(Error::root_delete());
    }
    delete_node(conn, node_id)?;
    Ok(ApplyOutcome { removed_thumbnail: node.thumb_ref, ..Default::default() })
}
