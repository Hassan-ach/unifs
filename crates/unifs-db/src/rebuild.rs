use std::collections::{BTreeMap, HashMap, VecDeque};

use rusqlite::Connection;
use unifs_types::{
    ChangeRecordHeader, DeviceId, NodeId, NodeKind, PartRecord, RequestId, SnapshotPayload,
    Timestamp, ValidateShape, VaultOp,
};

use crate::apply::{apply_projection, thumb_ref_for, JournaledOp};
use crate::codec;
use crate::database::{
    clear_projection_meta, insert_journal, read_device_id, read_local_revision, uuid_text,
    write_device_id, write_local_revision, write_pending_ops, write_rotation_marker,
    write_storage_config, write_vault_id,
};
use crate::error::Error;
use crate::model::{JournalKind, JournalState, RebuildOutcome, ThumbnailAsset};
use crate::records::{insert_node, insert_part, load_nodes};

fn deterministic_request(revision: u64, index: u32) -> Result<RequestId, Error> {
    let value = (0xD8u128 << 120) | (u128::from(revision) << 32) | u128::from(index);
    RequestId::parse_str(&uuid_text(&value.to_be_bytes())?).map_err(|_| Error::snapshot_invalid())
}

fn validate_records(
    snapshot: &SnapshotPayload,
    records: &[ChangeRecordHeader],
) -> Result<(), Error> {
    let mut expected = snapshot.revision.0;
    for record in records {
        record.validate_shape().map_err(|_| Error::record_sequence())?;
        if record.vault_id != snapshot.vault_id {
            return Err(Error::record_sequence());
        }
        let next = expected.checked_add(1).ok_or_else(Error::record_sequence)?;
        if record.revision.0 != next || record.base_revision.0 != expected {
            return Err(Error::record_sequence());
        }
        expected = record.revision.0;
    }
    Ok(())
}

fn insert_snapshot_nodes(
    conn: &Connection,
    snapshot: &SnapshotPayload,
    assets: &mut HashMap<NodeId, Vec<u8>>,
) -> Result<(), Error> {
    let root = snapshot
        .nodes
        .iter()
        .find(|node| node.parent_id.is_none())
        .ok_or_else(Error::snapshot_invalid)?;
    if let Some(bytes) = &root.inline_thumbnail {
        assets.insert(root.node_id, bytes.clone());
    }
    let root_thumb = root.inline_thumbnail.as_ref().map(|_| thumb_ref_for(root.node_id));
    insert_node(conn, root, root_thumb.as_deref())?;

    let mut by_parent: HashMap<NodeId, Vec<unifs_types::NodeRecord>> = HashMap::new();
    for node in &snapshot.nodes {
        if let Some(parent) = node.parent_id {
            by_parent.entry(parent).or_default().push(node.clone());
        }
    }
    let mut queue = VecDeque::from([root.node_id]);
    while let Some(parent) = queue.pop_front() {
        let mut children = by_parent.remove(&parent).unwrap_or_default();
        children.sort_by_key(|node| node.node_id);
        for child in children {
            if let Some(bytes) = &child.inline_thumbnail {
                assets.insert(child.node_id, bytes.clone());
            }
            let thumb = child.inline_thumbnail.as_ref().map(|_| thumb_ref_for(child.node_id));
            insert_node(conn, &child, thumb.as_deref())?;
            if child.kind == NodeKind::Folder {
                queue.push_back(child.node_id);
            }
        }
    }
    if !by_parent.is_empty() {
        return Err(Error::snapshot_invalid());
    }
    Ok(())
}

fn insert_snapshot_parts(conn: &Connection, parts: &[PartRecord]) -> Result<(), Error> {
    let mut by_file: BTreeMap<NodeId, Vec<PartRecord>> = BTreeMap::new();
    for part in parts {
        by_file.entry(part.file_id).or_default().push(part.clone());
    }
    for (file_id, mut file_parts) in by_file {
        file_parts.sort_by_key(|part| part.part_index.0);
        crate::apply::validate_parts(conn, file_id, &file_parts)?;
        for part in &file_parts {
            insert_part(conn, part)?;
        }
    }
    Ok(())
}

fn collect_outcome(
    op: &VaultOp,
    outcome: &crate::model::ApplyOutcome,
    assets: &mut HashMap<NodeId, Vec<u8>>,
) {
    if let Some(asset) = &outcome.thumbnail {
        assets.insert(asset.node_id, asset.bytes.clone());
    }
    match op {
        VaultOp::ThumbnailSet { node_id, inline_thumbnail: None } => {
            assets.remove(node_id);
        }
        VaultOp::NodeUpdated { node_id, patch } if matches!(patch.inline_thumbnail, Some(None)) => {
            assets.remove(node_id);
        }
        _ => {}
    }
}

pub(crate) fn rebuild_in(
    conn: &Connection,
    snapshot: &SnapshotPayload,
    records: &[ChangeRecordHeader],
    device_id: DeviceId,
    at: Timestamp,
) -> Result<RebuildOutcome, Error> {
    snapshot.validate_shape().map_err(|_| Error::snapshot_invalid())?;
    if let Some(existing) = read_device_id(conn)? {
        if existing != device_id {
            return Err(Error::device_mismatch());
        }
    }
    validate_records(snapshot, records)?;

    let reservations = {
        let mut statement =
            conn.prepare("SELECT transaction_id, account_id, reserved_bytes FROM reservations")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Vec<u8>>(1)?, row.get::<_, i64>(2)?))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    conn.execute("DELETE FROM reservations", [])?;
    conn.execute("DELETE FROM sync_state", [])?;
    conn.execute("DELETE FROM journal WHERE kind IN ('vault_apply', 'rebuild')", [])?;
    conn.execute("DELETE FROM nodes", [])?;
    conn.execute("DELETE FROM accounts", [])?;
    clear_projection_meta(conn)?;
    write_device_id(conn, device_id)?;
    write_vault_id(conn, snapshot.vault_id)?;
    write_storage_config(conn, &snapshot.storage_config)?;
    write_pending_ops(conn, &snapshot.pending_ops)?;
    let rotation = snapshot
        .pending_ops
        .iter()
        .find(|pending| pending.kind == unifs_types::PendingVaultOpKind::VaultKeyRotation)
        .map(|pending| crate::model::RotationMarker {
            scope: unifs_types::RotationScope::VaultKey,
            device_id: pending.started_by_device,
            started_at: pending.started_at,
        });
    write_rotation_marker(conn, rotation.as_ref())?;
    write_local_revision(conn, snapshot.revision)?;

    for account in &snapshot.accounts {
        crate::records::insert_account(conn, account)?;
    }
    for (transaction, account, bytes) in &reservations {
        let account_id = unifs_types::AccountId::parse_str(&uuid_text(account)?)
            .map_err(|_| Error::snapshot_invalid())?;
        if crate::records::account_exists(conn, account_id)? {
            conn.execute(
                "INSERT OR IGNORE INTO reservations
                 (transaction_id, account_id, reserved_bytes) VALUES (?1, ?2, ?3)",
                rusqlite::params![transaction, account, bytes],
            )?;
        }
    }

    let mut thumbnail_bytes: HashMap<NodeId, Vec<u8>> = HashMap::new();
    insert_snapshot_nodes(conn, snapshot, &mut thumbnail_bytes)?;
    insert_snapshot_parts(conn, &snapshot.parts)?;

    let rebuild_id = deterministic_request(snapshot.revision.0, u32::MAX)?;
    insert_journal(conn, rebuild_id, JournalKind::Rebuild, JournalState::Applied, &[], at)?;

    for record in records {
        for (index, op) in record.operations.iter().enumerate() {
            let operation_index = u32::try_from(index).map_err(|_| Error::record_sequence())?;
            let operation_id = deterministic_request(record.revision.0, operation_index)?;
            let payload =
                codec::encode(&JournaledOp { revision: record.revision, op: op.clone() })?;
            insert_journal(
                conn,
                operation_id,
                JournalKind::VaultApply,
                JournalState::Applied,
                &payload,
                at,
            )?;
            let outcome = apply_projection(conn, record.revision, op, at)?;
            collect_outcome(op, &outcome, &mut thumbnail_bytes);
        }
    }

    let mut thumbnails = Vec::new();
    for row in load_nodes(conn)? {
        if let Some(reference) = row.thumb_ref {
            if let Some(bytes) = thumbnail_bytes.remove(&row.record.node_id) {
                thumbnails.push(ThumbnailAsset {
                    node_id: row.record.node_id,
                    thumb_ref: reference,
                    bytes,
                });
            }
        }
    }
    thumbnails.sort_by_key(|asset| asset.node_id);

    Ok(RebuildOutcome {
        local_revision: read_local_revision(conn)?,
        applied_records: records.len(),
        thumbnails,
    })
}
