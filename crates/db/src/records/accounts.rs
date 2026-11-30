use rusqlite::{Connection, OptionalExtension};
use types::AccountRecord;

use crate::codec;
use crate::database::uuid_text;
use crate::error::Error;

use super::wire::{
    account_role_from, account_role_wire, account_status_from, account_status_wire, provider_from,
    provider_wire,
};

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
