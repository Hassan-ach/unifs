use rusqlite::{Connection, OptionalExtension};
use types::{
    AccountRecord, AccountRole, AccountStatus, AppHash, CloudObjectName, EncryptionMode, NodeId,
    NodeKind, NodeRecord, NodeStatus, PartIndex, PartRecord, PartStatus, ProviderHash, ProviderId,
    ProviderObjectId, ProviderTimestamp, Timestamp,
};

use crate::codec;
use crate::database::uuid_text;
use crate::error::Error;
use crate::model::NodeRow;

fn account_role_wire(value: AccountRole) -> &'static str {
    match value {
        AccountRole::Master => "master",
        AccountRole::Secondary => "secondary",
        AccountRole::Backup => "backup",
    }
}

fn account_role_from(value: &str) -> Result<AccountRole, Error> {
    match value {
        "master" => Ok(AccountRole::Master),
        "secondary" => Ok(AccountRole::Secondary),
        "backup" => Ok(AccountRole::Backup),
        _ => Err(Error::meta_invalid()),
    }
}

fn account_status_wire(value: AccountStatus) -> &'static str {
    match value {
        AccountStatus::Active => "active",
        AccountStatus::Disconnected => "disconnected",
    }
}

fn account_status_from(value: &str) -> Result<AccountStatus, Error> {
    match value {
        "active" => Ok(AccountStatus::Active),
        "disconnected" => Ok(AccountStatus::Disconnected),
        _ => Err(Error::meta_invalid()),
    }
}

fn node_kind_wire(value: NodeKind) -> &'static str {
    match value {
        NodeKind::File => "file",
        NodeKind::Folder => "folder",
    }
}

fn node_kind_from(value: &str) -> Result<NodeKind, Error> {
    match value {
        "file" => Ok(NodeKind::File),
        "folder" => Ok(NodeKind::Folder),
        _ => Err(Error::decode()),
    }
}

fn node_status_wire(value: NodeStatus) -> &'static str {
    match value {
        NodeStatus::Complete => "complete",
        NodeStatus::Flagged => "flagged",
        NodeStatus::Deleting => "deleting",
        NodeStatus::Pending => "pending",
    }
}

fn node_status_from(value: &str) -> Result<NodeStatus, Error> {
    match value {
        "complete" => Ok(NodeStatus::Complete),
        "flagged" => Ok(NodeStatus::Flagged),
        "deleting" => Ok(NodeStatus::Deleting),
        "pending" => Ok(NodeStatus::Pending),
        _ => Err(Error::decode()),
    }
}

fn encryption_mode_wire(value: EncryptionMode) -> &'static str {
    match value {
        EncryptionMode::Encrypted => "encrypted",
        EncryptionMode::Plain => "plain",
    }
}

fn encryption_mode_from(value: &str) -> Result<EncryptionMode, Error> {
    match value {
        "encrypted" => Ok(EncryptionMode::Encrypted),
        "plain" => Ok(EncryptionMode::Plain),
        _ => Err(Error::decode()),
    }
}

fn part_status_wire(value: PartStatus) -> &'static str {
    match value {
        PartStatus::Pending => "pending",
        PartStatus::Complete => "complete",
        PartStatus::Verified => "verified",
        PartStatus::Deleting => "deleting",
    }
}

fn part_status_from(value: &str) -> Result<PartStatus, Error> {
    match value {
        "pending" => Ok(PartStatus::Pending),
        "complete" => Ok(PartStatus::Complete),
        "verified" => Ok(PartStatus::Verified),
        "deleting" => Ok(PartStatus::Deleting),
        _ => Err(Error::decode()),
    }
}

fn provider_wire(value: ProviderId) -> &'static str {
    match value {
        ProviderId::Gdrive => "gdrive",
        ProviderId::Local => "local",
    }
}

fn provider_from(value: &str) -> Result<ProviderId, Error> {
    match value {
        "gdrive" => Ok(ProviderId::Gdrive),
        "local" => Ok(ProviderId::Local),
        _ => Err(Error::meta_invalid()),
    }
}

fn node_id_from_bytes(bytes: &[u8]) -> Result<NodeId, Error> {
    NodeId::parse_str(&uuid_text(bytes)?).map_err(|_| Error::decode())
}

fn optional_node_id(bytes: Option<Vec<u8>>) -> Result<Option<NodeId>, Error> {
    bytes.as_deref().map(node_id_from_bytes).transpose()
}

type AccountRaw = (Vec<u8>, String, String, String, String, Option<i64>, Option<i64>, Vec<u8>);

fn account_raw(row: &rusqlite::Row<'_>) -> rusqlite::Result<AccountRaw> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
    ))
}

fn account_from_raw(raw: AccountRaw) -> Result<AccountRecord, Error> {
    let (
        account_id,
        provider,
        display_identifier,
        status,
        role,
        total_capacity_bytes,
        used_capacity_bytes,
        provider_references,
    ) = raw;
    Ok(AccountRecord {
        account_id: types::AccountId::parse_str(&uuid_text(&account_id)?)
            .map_err(|_| Error::decode())?,
        provider: provider_from(&provider)?,
        display_identifier,
        status: account_status_from(&status)?,
        role: account_role_from(&role)?,
        total_capacity_bytes: total_capacity_bytes.map(codec::i64_to_u64).transpose()?,
        used_capacity_bytes: used_capacity_bytes.map(codec::i64_to_u64).transpose()?,
        provider_references: codec::decode(&provider_references)?,
    })
}

pub(crate) fn insert_account(conn: &Connection, record: &AccountRecord) -> Result<(), Error> {
    let references = codec::encode(&record.provider_references)?;
    conn.execute(
        "INSERT INTO accounts (
            account_id, provider, display_identifier, status, role,
            total_capacity_bytes, used_capacity_bytes, provider_references
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        rusqlite::params![
            record.account_id.wire_bytes().to_vec(),
            provider_wire(record.provider),
            record.display_identifier,
            account_status_wire(record.status),
            account_role_wire(record.role),
            record.total_capacity_bytes.map(codec::u64_to_i64).transpose()?,
            record.used_capacity_bytes.map(codec::u64_to_i64).transpose()?,
            references,
        ],
    )?;
    Ok(())
}

pub(crate) fn update_account(conn: &Connection, record: &AccountRecord) -> Result<(), Error> {
    let references = codec::encode(&record.provider_references)?;
    conn.execute(
        "UPDATE accounts SET
            provider = ?1,
            display_identifier = ?2,
            status = ?3,
            role = ?4,
            total_capacity_bytes = ?5,
            used_capacity_bytes = ?6,
            provider_references = ?7
         WHERE account_id = ?8",
        rusqlite::params![
            provider_wire(record.provider),
            record.display_identifier,
            account_status_wire(record.status),
            account_role_wire(record.role),
            record.total_capacity_bytes.map(codec::u64_to_i64).transpose()?,
            record.used_capacity_bytes.map(codec::u64_to_i64).transpose()?,
            references,
            record.account_id.wire_bytes().to_vec(),
        ],
    )?;
    Ok(())
}

pub(crate) fn load_account(
    conn: &Connection,
    account_id: types::AccountId,
) -> Result<Option<AccountRecord>, Error> {
    let raw = conn
        .query_row(
            "SELECT account_id, provider, display_identifier, status, role,
                    total_capacity_bytes, used_capacity_bytes, provider_references
             FROM accounts WHERE account_id = ?1",
            [account_id.wire_bytes().to_vec()],
            account_raw,
        )
        .optional()?;
    raw.map(account_from_raw).transpose()
}

pub(crate) fn load_accounts(conn: &Connection) -> Result<Vec<AccountRecord>, Error> {
    let mut statement = conn.prepare(
        "SELECT account_id, provider, display_identifier, status, role,
                total_capacity_bytes, used_capacity_bytes, provider_references
         FROM accounts ORDER BY account_id",
    )?;
    let rows = statement.query_map([], account_raw)?;
    let raw = rows.collect::<Result<Vec<_>, _>>()?;
    raw.into_iter().map(account_from_raw).collect()
}

pub(crate) fn delete_account(
    conn: &Connection,
    account_id: types::AccountId,
) -> Result<usize, Error> {
    let count = conn.execute(
        "DELETE FROM accounts WHERE account_id = ?1",
        [account_id.wire_bytes().to_vec()],
    )?;
    Ok(count)
}

pub(crate) fn account_exists(
    conn: &Connection,
    account_id: types::AccountId,
) -> Result<bool, Error> {
    let found: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM accounts WHERE account_id = ?1",
            [account_id.wire_bytes().to_vec()],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

pub(crate) fn master_exists(conn: &Connection) -> Result<bool, Error> {
    let found: Option<i64> = conn
        .query_row("SELECT 1 FROM accounts WHERE role = 'master'", [], |row| row.get(0))
        .optional()?;
    Ok(found.is_some())
}

pub(crate) fn account_part_count(
    conn: &Connection,
    account_id: types::AccountId,
) -> Result<u64, Error> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM parts WHERE account_id = ?1",
        [account_id.wire_bytes().to_vec()],
        |row| row.get(0),
    )?;
    codec::i64_to_u64(count)
}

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

type PartRaw = (
    Vec<u8>,
    i64,
    i64,
    i64,
    Vec<u8>,
    String,
    String,
    Option<Vec<u8>>,
    Option<Vec<u8>>,
    String,
    Option<i64>,
    String,
);

fn part_raw(row: &rusqlite::Row<'_>) -> rusqlite::Result<PartRaw> {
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
    ))
}

fn part_from_raw(raw: PartRaw) -> Result<PartRecord, Error> {
    let (
        file_id,
        part_index,
        byte_offset,
        byte_length,
        account_id,
        provider_object_id,
        cloud_object_name,
        provider_hash,
        app_hash,
        provider_modified_at,
        provider_modified_ms,
        status,
    ) = raw;
    Ok(PartRecord {
        file_id: NodeId::parse_str(&uuid_text(&file_id)?).map_err(|_| Error::decode())?,
        part_index: PartIndex(codec::i64_to_u32(part_index)?),
        byte_offset: codec::i64_to_u64(byte_offset)?,
        byte_length: codec::i64_to_u64(byte_length)?,
        account_id: types::AccountId::parse_str(&uuid_text(&account_id)?)
            .map_err(|_| Error::decode())?,
        provider_object_id: ProviderObjectId::new(provider_object_id)
            .map_err(|_| Error::decode())?,
        cloud_object_name: CloudObjectName::parse_hex(&cloud_object_name)
            .map_err(|_| Error::decode())?,
        provider_hash: match provider_hash {
            Some(bytes) => Some(codec::decode(&bytes)?),
            None => None,
        },
        app_hash: app_hash.map(|digest| AppHash { digest }),
        provider_modified_at: ProviderTimestamp {
            original_string: provider_modified_at,
            parsed_unix_ms: provider_modified_ms,
        },
        status: part_status_from(&status)?,
    })
}

pub(crate) fn insert_part(conn: &Connection, part: &PartRecord) -> Result<(), Error> {
    let provider_hash = part.provider_hash.as_ref().map(codec::encode).transpose()?;
    conn.execute(
        "INSERT INTO parts (
            file_id, part_index, byte_offset, byte_length, account_id,
            provider_object_id, cloud_object_name, provider_hash, app_hash,
            provider_modified_at, provider_modified_ms, status
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        rusqlite::params![
            part.file_id.wire_bytes().to_vec(),
            codec::u32_to_i64(part.part_index.0),
            codec::u64_to_i64(part.byte_offset)?,
            codec::u64_to_i64(part.byte_length)?,
            part.account_id.wire_bytes().to_vec(),
            part.provider_object_id.as_str(),
            part.cloud_object_name.to_lower_hex(),
            provider_hash,
            part.app_hash.as_ref().map(|hash| hash.digest.clone()),
            part.provider_modified_at.original_string,
            part.provider_modified_at.parsed_unix_ms,
            part_status_wire(part.status),
        ],
    )?;
    Ok(())
}

pub(crate) fn delete_parts(conn: &Connection, file_id: NodeId) -> Result<usize, Error> {
    let count =
        conn.execute("DELETE FROM parts WHERE file_id = ?1", [file_id.wire_bytes().to_vec()])?;
    Ok(count)
}

pub(crate) fn load_parts(conn: &Connection, file_id: NodeId) -> Result<Vec<PartRecord>, Error> {
    let mut statement = conn.prepare(
        "SELECT file_id, part_index, byte_offset, byte_length, account_id,
                provider_object_id, cloud_object_name, provider_hash, app_hash,
                provider_modified_at, provider_modified_ms, status
         FROM parts WHERE file_id = ?1 ORDER BY part_index",
    )?;
    let rows = statement.query_map([file_id.wire_bytes().to_vec()], part_raw)?;
    let raw = rows.collect::<Result<Vec<_>, _>>()?;
    raw.into_iter().map(part_from_raw).collect()
}

pub(crate) fn load_all_parts(conn: &Connection) -> Result<Vec<PartRecord>, Error> {
    let mut statement = conn.prepare(
        "SELECT file_id, part_index, byte_offset, byte_length, account_id,
                provider_object_id, cloud_object_name, provider_hash, app_hash,
                provider_modified_at, provider_modified_ms, status
         FROM parts ORDER BY file_id, part_index",
    )?;
    let rows = statement.query_map([], part_raw)?;
    let raw = rows.collect::<Result<Vec<_>, _>>()?;
    raw.into_iter().map(part_from_raw).collect()
}
