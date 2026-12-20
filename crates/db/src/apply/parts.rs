use rusqlite::Connection;
use types::{NodeKind, THUMBNAIL_MAX_BYTES};

use crate::error::Error;
use crate::model::{ApplyOutcome, ThumbnailAsset};
use crate::records::{account_exists, delete_parts, insert_part, load_node, update_thumbnail_ref};

use super::thumb_ref_for;

pub(crate) fn validate_parts(
    conn: &Connection,
    file_id: types::NodeId,
    parts: &[types::PartRecord],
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

pub(crate) fn apply_parts_set(
    conn: &Connection,
    file_id: types::NodeId,
    parts: &[types::PartRecord],
) -> Result<ApplyOutcome, Error> {
    validate_parts(conn, file_id, parts)?;
    delete_parts(conn, file_id)?;
    for part in parts {
        insert_part(conn, part)?;
    }
    Ok(ApplyOutcome::default())
}

pub(crate) fn apply_thumbnail_set(
    conn: &Connection,
    node_id: types::NodeId,
    inline_thumbnail: Option<&[u8]>,
) -> Result<ApplyOutcome, Error> {
    let node = load_node(conn, node_id)?.ok_or_else(Error::node_missing)?;
    let Some(bytes) = inline_thumbnail else {
        update_thumbnail_ref(conn, node_id, None)?;
        return Ok(ApplyOutcome { removed_thumbnail: node.thumb_ref, ..Default::default() });
    };
    if bytes.len() > THUMBNAIL_MAX_BYTES {
        return Err(Error::thumbnail_too_large());
    }
    let reference = thumb_ref_for(node_id);
    update_thumbnail_ref(conn, node_id, Some(&reference))?;
    let removed_thumbnail = node.thumb_ref.filter(|existing| existing != &reference);
    Ok(ApplyOutcome {
        thumbnail: Some(ThumbnailAsset { node_id, thumb_ref: reference, bytes: bytes.to_vec() }),
        removed_thumbnail,
    })
}
