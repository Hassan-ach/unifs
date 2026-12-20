use std::collections::BTreeMap;

use rusqlite::Connection;
use types::{
    AppHash, CloudObjectName, NodeId, PartIndex, PartRecord, ProviderObjectId, ProviderTimestamp,
};

use crate::codec;
use crate::database::uuid_text;
use crate::error::Error;

use super::wire::{part_status_from, part_status_wire};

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

pub(crate) fn stored_bytes_by_account(
    conn: &Connection,
) -> Result<BTreeMap<types::AccountId, u64>, Error> {
    let mut statement = conn.prepare(
        "SELECT account_id, COALESCE(SUM(byte_length), 0) FROM parts GROUP BY account_id",
    )?;
    let rows =
        statement.query_map([], |row| Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, i64>(1)?)))?;
    let raw = rows.collect::<Result<Vec<_>, _>>()?;
    raw.into_iter()
        .map(|(account_id, byte_length)| {
            let account_id = types::AccountId::parse_str(&uuid_text(&account_id)?)
                .map_err(|_| Error::decode())?;
            Ok((account_id, codec::i64_to_u64(byte_length)?))
        })
        .collect()
}
