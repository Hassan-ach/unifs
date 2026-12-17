use types::{
    AccountId, AccountRecord, DeviceId, PendingVaultOpSummary, StorageConfig, Timestamp,
    ValidateShape, VaultId, VaultRevision,
};

use crate::codec;
use crate::error::Error;
use crate::model::{RotationMarker, SyncState};

use super::{meta_store::*, *};

use crate::database::{
    read_device_id, read_local_revision, read_pending_ops, read_rotation_marker,
    read_storage_config, read_vault_id,
};

impl Database {
    pub fn initialize_vault(
        &mut self,
        vault_id: VaultId,
        device_id: DeviceId,
        storage_config: &StorageConfig,
    ) -> Result<(), Error> {
        storage_config.validate_shape().map_err(|_| Error::meta_invalid())?;
        let mut conn = self.lock()?;
        if let Some(existing) = read_device_id(&conn)? {
            if existing != device_id {
                return Err(Error::device_mismatch());
            }
        }
        if read_vault_id(&conn)?.is_some() {
            return Err(Error::already_initialized());
        }
        let config = codec::encode(storage_config)?;
        let pending = codec::encode(&Vec::<PendingVaultOpSummary>::new())?;
        let transaction_id = vault_id.to_string();
        let device = device_id.to_string();
        let tx = conn.transaction()?;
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
        let mut conn = self.lock()?;
        if let Some(existing) = read_device_id(&conn)? {
            if existing != device_id {
                return Err(Error::device_mismatch());
            }
        }
        if read_vault_id(&conn)?.is_some() {
            return Err(Error::already_initialized());
        }
        let config = codec::encode(storage_config)?;
        let pending = codec::encode(&Vec::<PendingVaultOpSummary>::new())?;
        let tx = conn.transaction()?;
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
        let conn = self.lock()?;
        read_vault_id(&conn)
    }

    pub fn bootstrap_vault_id(&self) -> Result<Option<VaultId>, Error> {
        let conn = self.lock()?;
        let Some(value) = meta_text(&conn, META_BOOTSTRAP_VAULT_ID)? else {
            return Ok(None);
        };
        VaultId::parse_str(&value).map(Some).map_err(|_| Error::meta_invalid())
    }

    pub fn insert_bootstrap_account(
        &mut self,
        record: &AccountRecord,
        bootstrap_vault_id: VaultId,
    ) -> Result<(), Error> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        put_text(&tx, META_BOOTSTRAP_VAULT_ID, &bootstrap_vault_id.to_string())?;
        crate::records::insert_account(&tx, record)?;
        tx.commit()?;
        Ok(())
    }

    pub fn update_bootstrap_account(&mut self, record: &AccountRecord) -> Result<(), Error> {
        let conn = self.lock()?;
        crate::records::update_account(&conn, record)
    }

    pub fn delete_bootstrap_account(&mut self, account_id: AccountId) -> Result<(), Error> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        crate::records::delete_account(&tx, account_id)?;
        if crate::records::load_accounts(&tx)?.is_empty() {
            delete_meta(&tx, META_BOOTSTRAP_VAULT_ID)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn clear_bootstrap_vault_id(&mut self) -> Result<(), Error> {
        let conn = self.lock()?;
        delete_meta(&conn, META_BOOTSTRAP_VAULT_ID)
    }

    pub fn set_bootstrap_vault_id(&mut self, vault_id: VaultId) -> Result<(), Error> {
        let conn = self.lock()?;
        put_text(&conn, META_BOOTSTRAP_VAULT_ID, &vault_id.to_string())
    }

    pub fn device_id(&self) -> Result<Option<DeviceId>, Error> {
        let conn = self.lock()?;
        read_device_id(&conn)
    }

    pub fn local_revision(&self) -> Result<VaultRevision, Error> {
        let conn = self.lock()?;
        read_local_revision(&conn)
    }

    pub fn storage_config(&self) -> Result<Option<StorageConfig>, Error> {
        let conn = self.lock()?;
        read_storage_config(&conn)
    }

    pub fn pending_ops(&self) -> Result<Vec<PendingVaultOpSummary>, Error> {
        let conn = self.lock()?;
        read_pending_ops(&conn)
    }

    pub fn rotation_marker(&self) -> Result<Option<RotationMarker>, Error> {
        let conn = self.lock()?;
        read_rotation_marker(&conn)
    }

    pub fn recovery_lookups(&self) -> Result<Vec<String>, Error> {
        let conn = self.lock()?;
        match meta_text(&conn, META_RECOVERY_LOOKUPS)? {
            Some(value) if !value.is_empty() => {
                Ok(value.split(',').map(ToOwned::to_owned).collect())
            }
            _ => Ok(Vec::new()),
        }
    }

    pub fn set_recovery_lookups(&mut self, values: &[String]) -> Result<(), Error> {
        let conn = self.lock()?;
        put_text(&conn, META_RECOVERY_LOOKUPS, &values.join(","))
    }

    pub fn set_recovery_acknowledged(
        &mut self,
        vault_id: types::VaultId,
        acknowledged: bool,
    ) -> Result<(), Error> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO recovery_ack (vault_id, acknowledged) VALUES (?1, ?2)
             ON CONFLICT(vault_id) DO UPDATE SET acknowledged = excluded.acknowledged",
            rusqlite::params![
                vault_id.wire_bytes().as_slice(),
                if acknowledged { 1i64 } else { 0i64 }
            ],
        )?;
        Ok(())
    }

    pub fn recovery_acknowledged(&self, vault_id: types::VaultId) -> Result<bool, Error> {
        let conn = self.lock()?;
        let mut statement =
            conn.prepare("SELECT acknowledged FROM recovery_ack WHERE vault_id = ?1")?;
        let mut rows = statement.query(rusqlite::params![vault_id.wire_bytes().as_slice()])?;
        match rows.next()? {
            Some(row) => Ok(row.get::<_, i64>(0)? == 1),
            None => Ok(false),
        }
    }
}
