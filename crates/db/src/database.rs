use std::fmt::Write as _;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension};
use rusqlite_migration::{Migrations, M};
use types::{
    AccountId, AccountRecord, ChangeRecordHeader, DeviceId, NodeId, PartRecord,
    PendingVaultOpSummary, RequestId, StorageConfig, Timestamp, ValidateShape, VaultId, VaultOp,
    VaultRevision,
};

use crate::codec;
use crate::error::Error;
use crate::model::{
    ApplyOutcome, JournalEntry, JournalKind, JournalState, NodeRow, Projection, Reservation,
    RotationMarker, SearchHit, SyncState,
};
use crate::schema::{LOCAL_SCHEMA_V1, SCHEMA_V1, SCHEMA_V2, SCHEMA_VERSION};

const META_SCHEMA_VERSION: &str = "schema_version";
const LOCAL_SCHEMA_LABEL: &str = "local-2";
const LOCAL_USER_VERSION: i64 = SCHEMA_VERSION;
const META_VAULT_ID: &str = "vault_id";
const META_BOOTSTRAP_VAULT_ID: &str = "bootstrap_vault_id";
const META_DEVICE_ID: &str = "device_id";
const META_LOCAL_REVISION: &str = "local_revision";
const META_STORAGE_CONFIG: &str = "storage_config";
const META_PENDING_OPS: &str = "pending_ops";
const META_ROTATION: &str = "rotation";
const META_RECOVERY_LOOKUPS: &str = "recovery_lookups";

#[derive(Debug)]
pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, Error> {
        let mut conn = Connection::open(path).map_err(|_| Error::open_failed())?;
        Self::prepare(&mut conn)?;
        Ok(Self { conn })
    }

    pub fn open_in_memory() -> Result<Self, Error> {
        let mut conn = Connection::open_in_memory()?;
        Self::prepare(&mut conn)?;
        Ok(Self { conn })
    }

    pub fn open_local(path: impl AsRef<Path>) -> Result<Self, Error> {
        let mut conn = Connection::open(path).map_err(|_| Error::open_failed())?;
        Self::prepare_local(&mut conn)?;
        Ok(Self { conn })
    }

    pub fn open_in_memory_local() -> Result<Self, Error> {
        let mut conn = Connection::open_in_memory()?;
        Self::prepare_local(&mut conn)?;
        Ok(Self { conn })
    }

    fn configure(conn: &mut Connection) -> Result<(), Error> {
        conn.pragma_update(None, "foreign_keys", 1)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Ok(())
    }

    fn prepare(conn: &mut Connection) -> Result<(), Error> {
        Self::configure(conn)?;
        let migrations = Migrations::new(vec![M::up(SCHEMA_V1), M::up(SCHEMA_V2)]);
        migrations.to_latest(conn).map_err(Self::migration_error)?;
        let user_version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if user_version != SCHEMA_VERSION {
            return Err(Error::schema_unsupported());
        }
        match meta_text(conn, META_SCHEMA_VERSION)? {
            None => put_text(conn, META_SCHEMA_VERSION, &SCHEMA_VERSION.to_string())?,
            Some(value) => {
                if value == LOCAL_SCHEMA_LABEL {
                    return Err(Error::schema_unsupported());
                }
                let parsed = value.parse::<i64>().map_err(|_| Error::schema_unsupported())?;
                if parsed > SCHEMA_VERSION {
                    return Err(Error::schema_unsupported());
                }
                if parsed != SCHEMA_VERSION {
                    put_text(conn, META_SCHEMA_VERSION, &SCHEMA_VERSION.to_string())?;
                }
            }
        }
        Ok(())
    }

    fn prepare_local(conn: &mut Connection) -> Result<(), Error> {
        Self::configure(conn)?;
        let user_version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if user_version == 0 {
            let tx = conn.transaction()?;
            tx.execute_batch(LOCAL_SCHEMA_V1)?;
            tx.pragma_update(None, "user_version", LOCAL_USER_VERSION)?;
            tx.commit()?;
            put_text(conn, META_SCHEMA_VERSION, LOCAL_SCHEMA_LABEL)?;
        } else if user_version != LOCAL_USER_VERSION {
            return Err(Error::schema_unsupported());
        }
        match meta_text(conn, META_SCHEMA_VERSION)? {
            Some(value) if value == LOCAL_SCHEMA_LABEL => Ok(()),
            _ => Err(Error::schema_unsupported()),
        }
    }

    fn migration_error(error: rusqlite_migration::Error) -> Error {
        match error {
            rusqlite_migration::Error::InvalidUserVersion
            | rusqlite_migration::Error::Unrecognized(_) => Error::schema_migration(),
            _ => Error::schema_unsupported(),
        }
    }

    pub fn record_command_completion(
        &mut self,
        request_id: RequestId,
        at: Timestamp,
    ) -> Result<(), Error> {
        self.conn.execute(
            "INSERT OR IGNORE INTO command_results (request_id, completed_at) VALUES (?1, ?2)",
            rusqlite::params![request_id.wire_bytes().as_slice(), at.unix_ms],
        )?;
        Ok(())
    }

    pub fn command_completed(&self, request_id: RequestId) -> Result<bool, Error> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM command_results WHERE request_id = ?1",
            rusqlite::params![request_id.wire_bytes().as_slice()],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }

    pub fn schema_version(&self) -> Result<u32, Error> {
        let value = meta_text(&self.conn, META_SCHEMA_VERSION)?.ok_or_else(Error::meta_invalid)?;
        if value == LOCAL_SCHEMA_LABEL {
            return u32::try_from(SCHEMA_VERSION).map_err(|_| Error::meta_invalid());
        }
        let parsed = value.parse::<u32>().map_err(|_| Error::meta_invalid())?;
        Ok(parsed)
    }

    pub fn initialize_vault(
        &mut self,
        vault_id: VaultId,
        device_id: DeviceId,
        storage_config: &StorageConfig,
    ) -> Result<(), Error> {
        storage_config.validate_shape().map_err(|_| Error::meta_invalid())?;
        if let Some(existing) = self.device_id()? {
            if existing != device_id {
                return Err(Error::device_mismatch());
            }
        }
        if self.vault_id()?.is_some() {
            return Err(Error::already_initialized());
        }
        let config = codec::encode(storage_config)?;
        let pending = codec::encode(&Vec::<PendingVaultOpSummary>::new())?;
        let transaction_id = vault_id.to_string();
        let device = device_id.to_string();
        let tx = self.conn.transaction()?;
        put_text(&tx, META_VAULT_ID, &transaction_id)?;
        put_text(&tx, META_DEVICE_ID, &device)?;
        put_text(&tx, META_LOCAL_REVISION, "0")?;
        put_blob(&tx, META_STORAGE_CONFIG, &config)?;
        put_blob(&tx, META_PENDING_OPS, &pending)?;
        delete_meta(&tx, META_ROTATION)?;
        tx.commit()?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn initialize_vault_with_snapshot(
        &mut self,
        vault_id: VaultId,
        device_id: DeviceId,
        storage_config: &StorageConfig,
        snapshot: &types::SnapshotPayload,
        recovery_lookups: &[String],
        at: Timestamp,
        sync: Option<&SyncState>,
    ) -> Result<crate::model::RebuildOutcome, Error> {
        storage_config.validate_shape().map_err(|_| Error::meta_invalid())?;
        if let Some(existing) = self.device_id()? {
            if existing != device_id {
                return Err(Error::device_mismatch());
            }
        }
        if self.vault_id()?.is_some() {
            return Err(Error::already_initialized());
        }
        let config = codec::encode(storage_config)?;
        let pending = codec::encode(&Vec::<PendingVaultOpSummary>::new())?;
        let tx = self.conn.transaction()?;
        put_text(&tx, META_VAULT_ID, &vault_id.to_string())?;
        put_text(&tx, META_DEVICE_ID, &device_id.to_string())?;
        put_text(&tx, META_LOCAL_REVISION, "0")?;
        put_blob(&tx, META_STORAGE_CONFIG, &config)?;
        put_blob(&tx, META_PENDING_OPS, &pending)?;
        delete_meta(&tx, META_ROTATION)?;
        put_text(&tx, META_RECOVERY_LOOKUPS, &recovery_lookups.join(","))?;
        let outcome = crate::rebuild::rebuild_in(&tx, snapshot, &[], device_id, at)?;
        if let Some(sync) = sync {
            crate::control::write_sync_state(&tx, sync)?;
        }
        tx.commit()?;
        Ok(outcome)
    }

    pub fn vault_id(&self) -> Result<Option<VaultId>, Error> {
        read_vault_id(&self.conn)
    }

    pub fn bootstrap_vault_id(&self) -> Result<Option<VaultId>, Error> {
        let Some(value) = meta_text(&self.conn, META_BOOTSTRAP_VAULT_ID)? else {
            return Ok(None);
        };
        VaultId::parse_str(&value).map(Some).map_err(|_| Error::meta_invalid())
    }

    pub fn insert_bootstrap_account(
        &mut self,
        record: &AccountRecord,
        bootstrap_vault_id: VaultId,
    ) -> Result<(), Error> {
        let tx = self.conn.transaction()?;
        put_text(&tx, META_BOOTSTRAP_VAULT_ID, &bootstrap_vault_id.to_string())?;
        crate::records::insert_account(&tx, record)?;
        tx.commit()?;
        Ok(())
    }

    pub fn update_bootstrap_account(&mut self, record: &AccountRecord) -> Result<(), Error> {
        crate::records::update_account(&self.conn, record)
    }

    pub fn delete_bootstrap_account(&mut self, account_id: AccountId) -> Result<(), Error> {
        let tx = self.conn.transaction()?;
        crate::records::delete_account(&tx, account_id)?;
        if crate::records::load_accounts(&tx)?.is_empty() {
            delete_meta(&tx, META_BOOTSTRAP_VAULT_ID)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn clear_bootstrap_vault_id(&mut self) -> Result<(), Error> {
        delete_meta(&self.conn, META_BOOTSTRAP_VAULT_ID)
    }

    pub fn set_bootstrap_vault_id(&mut self, vault_id: VaultId) -> Result<(), Error> {
        put_text(&self.conn, META_BOOTSTRAP_VAULT_ID, &vault_id.to_string())
    }

    pub fn device_id(&self) -> Result<Option<DeviceId>, Error> {
        read_device_id(&self.conn)
    }

    pub fn local_revision(&self) -> Result<VaultRevision, Error> {
        read_local_revision(&self.conn)
    }

    pub fn storage_config(&self) -> Result<Option<StorageConfig>, Error> {
        read_storage_config(&self.conn)
    }

    pub fn pending_ops(&self) -> Result<Vec<PendingVaultOpSummary>, Error> {
        read_pending_ops(&self.conn)
    }

    pub fn rotation_marker(&self) -> Result<Option<RotationMarker>, Error> {
        read_rotation_marker(&self.conn)
    }

    pub fn recovery_lookups(&self) -> Result<Vec<String>, Error> {
        match meta_text(&self.conn, META_RECOVERY_LOOKUPS)? {
            Some(value) if !value.is_empty() => {
                Ok(value.split(',').map(ToOwned::to_owned).collect())
            }
            _ => Ok(Vec::new()),
        }
    }

    pub fn set_recovery_lookups(&mut self, values: &[String]) -> Result<(), Error> {
        put_text(&self.conn, META_RECOVERY_LOOKUPS, &values.join(","))
    }

    pub fn append_journal(
        &mut self,
        operation_id: RequestId,
        kind: JournalKind,
        payload: &[u8],
        at: Timestamp,
    ) -> Result<(), Error> {
        insert_journal(&self.conn, operation_id, kind, JournalState::Pending, payload, at)
    }

    pub fn append_vault_op(
        &mut self,
        operation_id: RequestId,
        revision: VaultRevision,
        op: &VaultOp,
        at: Timestamp,
    ) -> Result<(), Error> {
        let tx = self.conn.transaction()?;
        crate::apply::insert_guarded_entry(&tx, operation_id, revision, op, at)?;
        tx.commit()?;
        Ok(())
    }

    pub fn mark_journal_failed(
        &mut self,
        operation_id: RequestId,
        at: Timestamp,
    ) -> Result<(), Error> {
        let entry =
            read_journal_entry(&self.conn, operation_id)?.ok_or_else(Error::journal_missing)?;
        if entry.state != JournalState::Pending {
            return Err(Error::journal_not_pending());
        }
        set_journal_state(&self.conn, operation_id, JournalState::Failed, at)
    }

    pub fn journal_entry(&self, operation_id: RequestId) -> Result<Option<JournalEntry>, Error> {
        read_journal_entry(&self.conn, operation_id)
    }

    pub fn update_journal_payload(
        &mut self,
        operation_id: RequestId,
        payload: &[u8],
        at: Timestamp,
    ) -> Result<(), Error> {
        let entry =
            read_journal_entry(&self.conn, operation_id)?.ok_or_else(Error::journal_missing)?;
        if entry.state != JournalState::Pending {
            return Err(Error::journal_not_pending());
        }
        self.conn.execute(
            "UPDATE journal SET payload = ?1, updated_at = ?2 WHERE operation_id = ?3",
            rusqlite::params![payload, at.unix_ms, operation_id.wire_bytes().to_vec()],
        )?;
        Ok(())
    }

    pub fn mark_journal_applied(
        &mut self,
        operation_id: RequestId,
        at: Timestamp,
    ) -> Result<(), Error> {
        let entry =
            read_journal_entry(&self.conn, operation_id)?.ok_or_else(Error::journal_missing)?;
        if entry.state != JournalState::Pending {
            return Err(Error::journal_not_pending());
        }
        set_journal_state(&self.conn, operation_id, JournalState::Applied, at)
    }

    pub fn remove_journal_entry(&mut self, operation_id: RequestId) -> Result<(), Error> {
        self.conn.execute(
            "DELETE FROM journal WHERE operation_id = ?1",
            [operation_id.wire_bytes().to_vec()],
        )?;
        Ok(())
    }

    pub fn apply(
        &mut self,
        revision: VaultRevision,
        op: &VaultOp,
        operation_id: RequestId,
        at: Timestamp,
    ) -> Result<ApplyOutcome, Error> {
        let tx = self.conn.transaction()?;
        let outcome = crate::apply::apply_guarded(&tx, revision, op, operation_id, at)?;
        tx.commit()?;
        Ok(outcome)
    }

    pub fn commit_op(
        &mut self,
        operation_id: RequestId,
        revision: VaultRevision,
        op: &VaultOp,
        at: Timestamp,
    ) -> Result<ApplyOutcome, Error> {
        let tx = self.conn.transaction()?;
        crate::apply::insert_guarded_entry(&tx, operation_id, revision, op, at)?;
        let outcome = crate::apply::apply_guarded(&tx, revision, op, operation_id, at)?;
        tx.commit()?;
        Ok(outcome)
    }

    pub fn apply_change_record(
        &mut self,
        record: &ChangeRecordHeader,
        operation_ids: &[RequestId],
        at: Timestamp,
    ) -> Result<Vec<ApplyOutcome>, Error> {
        record.validate_shape().map_err(|_| Error::record_sequence())?;
        if self.vault_id()? != Some(record.vault_id) {
            return Err(Error::record_sequence());
        }
        let current = self.local_revision()?;
        if record.revision.0 != current.0 + 1 || record.base_revision != current {
            return Err(Error::record_sequence());
        }
        if operation_ids.len() != record.operations.len() {
            return Err(Error::record_sequence());
        }
        let tx = self.conn.transaction()?;
        let mut outcomes = Vec::with_capacity(record.operations.len());
        for (op, operation_id) in record.operations.iter().zip(operation_ids) {
            crate::apply::insert_guarded_entry(&tx, *operation_id, record.revision, op, at)?;
            outcomes.push(crate::apply::apply_guarded(
                &tx,
                record.revision,
                op,
                *operation_id,
                at,
            )?);
        }
        tx.commit()?;
        Ok(outcomes)
    }

    pub fn journal_entries(&self, kind: Option<JournalKind>) -> Result<Vec<JournalEntry>, Error> {
        let raw = match kind {
            Some(kind) => {
                let mut statement = self.conn.prepare(
                    "SELECT operation_id, kind, state, payload, created_at, updated_at
                     FROM journal WHERE kind = ?1 ORDER BY created_at, operation_id",
                )?;
                let rows = statement.query_map([kind.as_str()], journal_raw)?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
            None => {
                let mut statement = self.conn.prepare(
                    "SELECT operation_id, kind, state, payload, created_at, updated_at
                     FROM journal ORDER BY created_at, operation_id",
                )?;
                let rows = statement.query_map([], journal_raw)?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
        };
        raw.into_iter().map(journal_from_raw).collect()
    }

    pub fn accounts(&self) -> Result<Vec<AccountRecord>, Error> {
        crate::records::load_accounts(&self.conn)
    }

    pub fn account(&self, account_id: AccountId) -> Result<Option<AccountRecord>, Error> {
        crate::records::load_account(&self.conn, account_id)
    }

    pub fn nodes(&self) -> Result<Vec<NodeRow>, Error> {
        crate::records::load_nodes(&self.conn)
    }

    pub fn node(&self, node_id: NodeId) -> Result<Option<NodeRow>, Error> {
        crate::records::load_node(&self.conn, node_id)
    }

    pub fn root_node(&self) -> Result<Option<NodeRow>, Error> {
        crate::records::root_node(&self.conn)
    }

    pub fn children_of(&self, folder_id: NodeId) -> Result<Vec<NodeRow>, Error> {
        crate::records::children_of(&self.conn, folder_id)
    }

    pub fn parts(&self, file_id: NodeId) -> Result<Vec<PartRecord>, Error> {
        crate::records::load_parts(&self.conn, file_id)
    }

    pub fn thumbnail_ref(&self, node_id: NodeId) -> Result<Option<String>, Error> {
        Ok(crate::records::load_node(&self.conn, node_id)?.and_then(|row| row.thumb_ref))
    }

    pub fn projection(&self) -> Result<Projection, Error> {
        Ok(Projection {
            vault_id: self.vault_id()?,
            local_revision: self.local_revision()?,
            storage_config: self.storage_config()?,
            pending_ops: self.pending_ops()?,
            accounts: self.accounts()?,
            nodes: self.nodes()?,
            parts: crate::records::load_all_parts(&self.conn)?,
        })
    }

    pub fn rebuild(
        &mut self,
        snapshot: &types::SnapshotPayload,
        records: &[ChangeRecordHeader],
        device_id: DeviceId,
        at: Timestamp,
    ) -> Result<crate::model::RebuildOutcome, Error> {
        self.rebuild_with_sync_state(snapshot, records, device_id, at, None)
    }

    pub fn rebuild_with_sync_state(
        &mut self,
        snapshot: &types::SnapshotPayload,
        records: &[ChangeRecordHeader],
        device_id: DeviceId,
        at: Timestamp,
        sync: Option<&SyncState>,
    ) -> Result<crate::model::RebuildOutcome, Error> {
        let tx = self.conn.transaction()?;
        let outcome = crate::rebuild::rebuild_in(&tx, snapshot, records, device_id, at)?;
        if let Some(sync) = sync {
            crate::control::write_sync_state(&tx, sync)?;
        }
        tx.commit()?;
        Ok(outcome)
    }

    pub fn search(&self, query: &str, limit: u32) -> Result<Vec<SearchHit>, Error> {
        crate::search::search(&self.conn, query, limit)
    }

    pub fn reserve(
        &mut self,
        transaction_id: RequestId,
        account_id: AccountId,
        bytes: u64,
    ) -> Result<(), Error> {
        crate::control::reserve(&self.conn, transaction_id, account_id, bytes)
    }

    pub fn release_reservation(
        &mut self,
        transaction_id: RequestId,
        account_id: AccountId,
    ) -> Result<bool, Error> {
        crate::control::release_reservation(&self.conn, transaction_id, account_id)
    }

    pub fn release_transaction(&mut self, transaction_id: RequestId) -> Result<u64, Error> {
        crate::control::release_transaction(&self.conn, transaction_id)
    }

    pub fn reserved_bytes(&self, account_id: AccountId) -> Result<u64, Error> {
        crate::control::reserved_bytes(&self.conn, account_id)
    }

    pub fn reservations(&self) -> Result<Vec<Reservation>, Error> {
        crate::control::reservations(&self.conn)
    }

    pub fn release_orphaned_reservations(&mut self) -> Result<u64, Error> {
        crate::control::release_orphaned_reservations(&self.conn)
    }

    pub fn sync_state(&self) -> Result<SyncState, Error> {
        crate::control::read_sync_state(&self.conn)
    }

    pub fn set_sync_state(&mut self, state: &SyncState) -> Result<(), Error> {
        let tx = self.conn.transaction()?;
        crate::control::write_sync_state(&tx, state)?;
        tx.commit()?;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn connection(&self) -> &Connection {
        &self.conn
    }
}

type JournalRaw = (Vec<u8>, String, String, Vec<u8>, i64, i64);

fn journal_raw(row: &rusqlite::Row<'_>) -> rusqlite::Result<JournalRaw> {
    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?))
}

fn journal_from_raw(raw: JournalRaw) -> Result<JournalEntry, Error> {
    let (operation_id, kind, state, payload, created_at, updated_at) = raw;
    Ok(JournalEntry {
        operation_id: request_id_from_bytes(&operation_id)?,
        kind: JournalKind::from_wire(&kind)?,
        state: JournalState::from_wire(&state)?,
        payload,
        created_at: Timestamp { unix_ms: created_at },
        updated_at: Timestamp { unix_ms: updated_at },
    })
}

pub(crate) fn request_id_from_bytes(bytes: &[u8]) -> Result<RequestId, Error> {
    RequestId::parse_str(&uuid_text(bytes)?).map_err(|_| Error::decode())
}

pub(crate) fn uuid_text(bytes: &[u8]) -> Result<String, Error> {
    if bytes.len() != 16 {
        return Err(Error::decode());
    }
    let mut out = String::with_capacity(36);
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        write!(out, "{byte:02x}").map_err(|_| Error::decode())?;
    }
    Ok(out)
}

pub(crate) fn read_vault_id(conn: &Connection) -> Result<Option<VaultId>, Error> {
    let Some(value) = meta_text(conn, META_VAULT_ID)? else {
        return Ok(None);
    };
    VaultId::parse_str(&value).map(Some).map_err(|_| Error::meta_invalid())
}

pub(crate) fn read_device_id(conn: &Connection) -> Result<Option<DeviceId>, Error> {
    let Some(value) = meta_text(conn, META_DEVICE_ID)? else {
        return Ok(None);
    };
    DeviceId::parse_str(&value).map(Some).map_err(|_| Error::meta_invalid())
}

pub(crate) fn write_vault_id(conn: &Connection, value: VaultId) -> Result<(), Error> {
    put_text(conn, META_VAULT_ID, &value.to_string())
}

pub(crate) fn write_device_id(conn: &Connection, value: DeviceId) -> Result<(), Error> {
    put_text(conn, META_DEVICE_ID, &value.to_string())
}

pub(crate) fn clear_projection_meta(conn: &Connection) -> Result<(), Error> {
    for key in
        [META_VAULT_ID, META_LOCAL_REVISION, META_STORAGE_CONFIG, META_PENDING_OPS, META_ROTATION]
    {
        delete_meta(conn, key)?;
    }
    Ok(())
}

pub(crate) fn read_local_revision(conn: &Connection) -> Result<VaultRevision, Error> {
    let Some(value) = meta_text(conn, META_LOCAL_REVISION)? else {
        return Ok(VaultRevision(0));
    };
    let parsed = value.parse::<u64>().map_err(|_| Error::meta_invalid())?;
    Ok(VaultRevision(parsed))
}

pub(crate) fn read_storage_config(conn: &Connection) -> Result<Option<StorageConfig>, Error> {
    let Some(bytes) = meta_blob(conn, META_STORAGE_CONFIG)? else {
        return Ok(None);
    };
    let config: StorageConfig = codec::decode(&bytes)?;
    config.validate_shape().map_err(|_| Error::meta_invalid())?;
    Ok(Some(config))
}

pub(crate) fn read_pending_ops(conn: &Connection) -> Result<Vec<PendingVaultOpSummary>, Error> {
    let Some(bytes) = meta_blob(conn, META_PENDING_OPS)? else {
        return Ok(Vec::new());
    };
    let mut pending: Vec<PendingVaultOpSummary> = codec::decode(&bytes)?;
    for summary in &pending {
        summary.validate_shape().map_err(|_| Error::meta_invalid())?;
    }
    pending.sort_by(|left, right| left.op_id.as_bytes().cmp(right.op_id.as_bytes()));
    Ok(pending)
}

pub(crate) fn read_rotation_marker(conn: &Connection) -> Result<Option<RotationMarker>, Error> {
    let Some(bytes) = meta_blob(conn, META_ROTATION)? else {
        return Ok(None);
    };
    codec::decode(&bytes).map(Some)
}

pub(crate) fn write_local_revision(conn: &Connection, value: VaultRevision) -> Result<(), Error> {
    put_text(conn, META_LOCAL_REVISION, &value.0.to_string())
}

pub(crate) fn write_storage_config(conn: &Connection, value: &StorageConfig) -> Result<(), Error> {
    let encoded = codec::encode(value)?;
    put_blob(conn, META_STORAGE_CONFIG, &encoded)
}

pub(crate) fn write_pending_ops(
    conn: &Connection,
    value: &[PendingVaultOpSummary],
) -> Result<(), Error> {
    let encoded = codec::encode(&value)?;
    put_blob(conn, META_PENDING_OPS, &encoded)
}

pub(crate) fn write_rotation_marker(
    conn: &Connection,
    value: Option<&RotationMarker>,
) -> Result<(), Error> {
    match value {
        Some(marker) => {
            let encoded = codec::encode(marker)?;
            put_blob(conn, META_ROTATION, &encoded)
        }
        None => delete_meta(conn, META_ROTATION),
    }
}

pub(crate) fn read_journal_entry(
    conn: &Connection,
    operation_id: RequestId,
) -> Result<Option<JournalEntry>, Error> {
    let raw = conn
        .query_row(
            "SELECT operation_id, kind, state, payload, created_at, updated_at
             FROM journal WHERE operation_id = ?1",
            [operation_id.wire_bytes().to_vec()],
            journal_raw,
        )
        .optional()?;
    raw.map(journal_from_raw).transpose()
}

pub(crate) fn insert_journal(
    conn: &Connection,
    operation_id: RequestId,
    kind: JournalKind,
    state: JournalState,
    payload: &[u8],
    at: Timestamp,
) -> Result<(), Error> {
    if read_journal_entry(conn, operation_id)?.is_some() {
        return Err(Error::journal_exists());
    }
    conn.execute(
        "INSERT INTO journal (operation_id, kind, state, payload, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        rusqlite::params![
            operation_id.wire_bytes().to_vec(),
            kind.as_str(),
            state.as_str(),
            payload,
            at.unix_ms,
        ],
    )?;
    Ok(())
}

pub(crate) fn set_journal_state(
    conn: &Connection,
    operation_id: RequestId,
    state: JournalState,
    at: Timestamp,
) -> Result<(), Error> {
    conn.execute(
        "UPDATE journal SET state = ?1, updated_at = ?2 WHERE operation_id = ?3",
        rusqlite::params![state.as_str(), at.unix_ms, operation_id.wire_bytes().to_vec(),],
    )?;
    Ok(())
}

fn meta_text(conn: &Connection, key: &str) -> Result<Option<String>, Error> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| row.get::<_, String>(0))
        .optional()
        .map_err(Into::into)
}

fn meta_blob(conn: &Connection, key: &str) -> Result<Option<Vec<u8>>, Error> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| row.get::<_, Vec<u8>>(0))
        .optional()
        .map_err(Into::into)
}

fn put_text(conn: &Connection, key: &str, value: &str) -> Result<(), Error> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        rusqlite::params![key, value],
    )?;
    Ok(())
}

fn put_blob(conn: &Connection, key: &str, value: &[u8]) -> Result<(), Error> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        rusqlite::params![key, value],
    )?;
    Ok(())
}

fn delete_meta(conn: &Connection, key: &str) -> Result<(), Error> {
    conn.execute("DELETE FROM meta WHERE key = ?1", [key])?;
    Ok(())
}
