use rusqlite::{Connection, OptionalExtension};
use types::{AppHash, NodeId, NodeRecord, ProviderHash, Timestamp};

use crate::codec;
use crate::error::Error;
use crate::model::NodeRow;

use super::wire::{
    encryption_mode_from, encryption_mode_wire, node_id_from_bytes, node_kind_from, node_kind_wire,
    node_status_from, node_status_wire, optional_node_id,
};

type NodeRaw = (
    Vec<u8>,
    Option<Vec<u8>>,
    String,
    String,
    i64,
    i64,
    Option<String>,
    Option<i64>,
    Option<i64>,
    String,
    i64,
    Option<Vec<u8>>,
    Option<Vec<u8>>,
    String,
    Option<Vec<u8>>,
    Option<String>,
);

fn node_raw(row: &rusqlite::Row<'_>) -> rusqlite::Result<NodeRaw> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
        row.get(8)?,
        row.get(9)?,
        row.get(10)?,
        row.get(11)?,
        row.get(12)?,
        row.get(13)?,
        row.get(14)?,
        row.get(15)?,
    ))
}

fn node_from_raw(raw: NodeRaw) -> Result<NodeRow, Error> {
    let (
        node_id,
        parent_id,
        kind,
        name,
        created_at,
        modified_at,
        mime_type,
        size_bytes,
        stored_size_bytes,
        encryption_mode,
        key_version,
        provider_hash,
        app_hash,
        status,
        media_metadata,
        thumb_ref,
    ) = raw;
    let provider_hash = match provider_hash {
        Some(bytes) => Some(codec::decode::<ProviderHash>(&bytes)?),
        None => None,
    };
    let app_hash = app_hash.map(|digest| AppHash { digest });
    let media_metadata = match media_metadata {
        Some(bytes) => Some(codec::decode(&bytes)?),
        None => None,
    };
    Ok(NodeRow {
        record: NodeRecord {
            node_id: node_id_from_bytes(&node_id)?,
            parent_id: optional_node_id(parent_id)?,
            kind: node_kind_from(&kind)?,
            name,
            created_at: Timestamp { unix_ms: created_at },
            modified_at: Timestamp { unix_ms: modified_at },
            mime_type,
            size_bytes: size_bytes.map(codec::i64_to_u64).transpose()?,
            stored_size_bytes: stored_size_bytes.map(codec::i64_to_u64).transpose()?,
            encryption_mode: encryption_mode_from(&encryption_mode)?,
            key_version: types::KeyVersion(codec::i64_to_u32(key_version)?),
            provider_hash,
            app_hash,
            status: node_status_from(&status)?,
            media_metadata,
            inline_thumbnail: None,
        },
        thumb_ref,
    })
}

const NODE_COLUMNS: &str = "node_id, parent_id, kind, name, created_at, modified_at,
    mime_type, size_bytes, stored_size_bytes, encryption_mode, key_version,
    provider_hash, app_hash, status, media_metadata, thumb_ref";

pub(crate) fn insert_node(
    conn: &Connection,
    record: &NodeRecord,
    thumb_ref: Option<&str>,
) -> Result<(), Error> {
    let provider_hash = record.provider_hash.as_ref().map(codec::encode).transpose()?;
    let media_metadata = record.media_metadata.as_ref().map(codec::encode).transpose()?;
    conn.execute(
        "INSERT INTO nodes (
            node_id, parent_id, kind, name, created_at, modified_at, mime_type,
            size_bytes, stored_size_bytes, encryption_mode, key_version,
            provider_hash, app_hash, status, media_metadata, thumb_ref
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        rusqlite::params![
            record.node_id.wire_bytes().to_vec(),
            record.parent_id.map(|id| id.wire_bytes().to_vec()),
            node_kind_wire(record.kind),
            record.name,
            record.created_at.unix_ms,
            record.modified_at.unix_ms,
            record.mime_type,
            record.size_bytes.map(codec::u64_to_i64).transpose()?,
            record.stored_size_bytes.map(codec::u64_to_i64).transpose()?,
            encryption_mode_wire(record.encryption_mode),
            codec::u32_to_i64(record.key_version.0),
            provider_hash,
            record.app_hash.as_ref().map(|hash| hash.digest.clone()),
            node_status_wire(record.status),
            media_metadata,
            thumb_ref,
        ],
    )?;
    Ok(())
}

pub(crate) fn update_node(
    conn: &Connection,
    record: &NodeRecord,
    thumb_ref: Option<&str>,
) -> Result<(), Error> {
    let provider_hash = record.provider_hash.as_ref().map(codec::encode).transpose()?;
    let media_metadata = record.media_metadata.as_ref().map(codec::encode).transpose()?;
    conn.execute(
        "UPDATE nodes SET
            name = ?1,
            modified_at = ?2,
            mime_type = ?3,
            size_bytes = ?4,
            stored_size_bytes = ?5,
            encryption_mode = ?6,
            key_version = ?7,
            provider_hash = ?8,
            app_hash = ?9,
            status = ?10,
            media_metadata = ?11,
            thumb_ref = ?12
         WHERE node_id = ?13",
        rusqlite::params![
            record.name,
            record.modified_at.unix_ms,
            record.mime_type,
            record.size_bytes.map(codec::u64_to_i64).transpose()?,
            record.stored_size_bytes.map(codec::u64_to_i64).transpose()?,
            encryption_mode_wire(record.encryption_mode),
            codec::u32_to_i64(record.key_version.0),
            provider_hash,
            record.app_hash.as_ref().map(|hash| hash.digest.clone()),
            node_status_wire(record.status),
            media_metadata,
            thumb_ref,
            record.node_id.wire_bytes().to_vec(),
        ],
    )?;
    Ok(())
}

pub(crate) fn move_node(
    conn: &Connection,
    node_id: NodeId,
    parent_id: NodeId,
) -> Result<(), Error> {
    conn.execute(
        "UPDATE nodes SET parent_id = ?1 WHERE node_id = ?2",
        rusqlite::params![parent_id.wire_bytes().to_vec(), node_id.wire_bytes().to_vec()],
    )?;
    Ok(())
}

pub(crate) fn update_thumbnail_ref(
    conn: &Connection,
    node_id: NodeId,
    thumb_ref: Option<&str>,
) -> Result<(), Error> {
    conn.execute(
        "UPDATE nodes SET thumb_ref = ?1 WHERE node_id = ?2",
        rusqlite::params![thumb_ref, node_id.wire_bytes().to_vec()],
    )?;
    Ok(())
}

pub(crate) fn load_node(conn: &Connection, node_id: NodeId) -> Result<Option<NodeRow>, Error> {
    let sql = format!("SELECT {NODE_COLUMNS} FROM nodes WHERE node_id = ?1");
    let raw = conn.query_row(&sql, [node_id.wire_bytes().to_vec()], node_raw).optional()?;
    raw.map(node_from_raw).transpose()
}

pub(crate) fn load_nodes(conn: &Connection) -> Result<Vec<NodeRow>, Error> {
    let sql = format!("SELECT {NODE_COLUMNS} FROM nodes ORDER BY node_id");
    let mut statement = conn.prepare(&sql)?;
    let rows = statement.query_map([], node_raw)?;
    let raw = rows.collect::<Result<Vec<_>, _>>()?;
    raw.into_iter().map(node_from_raw).collect()
}

pub(crate) fn root_node(conn: &Connection) -> Result<Option<NodeRow>, Error> {
    let sql = format!("SELECT {NODE_COLUMNS} FROM nodes WHERE parent_id IS NULL");
    let raw = conn.query_row(&sql, [], node_raw).optional()?;
    raw.map(node_from_raw).transpose()
}

pub(crate) fn children_of(conn: &Connection, parent_id: NodeId) -> Result<Vec<NodeRow>, Error> {
    let sql =
        format!("SELECT {NODE_COLUMNS} FROM nodes WHERE parent_id = ?1 ORDER BY name, node_id");
    let mut statement = conn.prepare(&sql)?;
    let rows = statement.query_map([parent_id.wire_bytes().to_vec()], node_raw)?;
    let raw = rows.collect::<Result<Vec<_>, _>>()?;
    raw.into_iter().map(node_from_raw).collect()
}

pub(crate) fn delete_node(conn: &Connection, node_id: NodeId) -> Result<usize, Error> {
    let count =
        conn.execute("DELETE FROM nodes WHERE node_id = ?1", [node_id.wire_bytes().to_vec()])?;
    Ok(count)
}
