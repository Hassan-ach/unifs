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

    /// Record whether the user has acknowledged the current recovery set.
    ///
    /// The row is device-local and survives a crash between upload and `Done`.
    pub fn set_recovery_acknowledged(
        &mut self,
        vault_id: types::VaultId,
        acknowledged: bool,
    ) -> Result<(), Error> {
        self.conn.execute(
            "INSERT INTO recovery_ack (vault_id, acknowledged) VALUES (?1, ?2)
             ON CONFLICT(vault_id) DO UPDATE SET acknowledged = excluded.acknowledged",
            rusqlite::params![
                vault_id.wire_bytes().as_slice(),
                if acknowledged { 1i64 } else { 0i64 }
            ],
        )?;
        Ok(())
    }

    /// Whether the user acknowledged the recovery set for this vault.
    ///
    /// A missing row means "not acknowledged": a fresh or crashing create or
    /// rotate must prompt before the next destructive step.
    pub fn recovery_acknowledged(&self, vault_id: types::VaultId) -> Result<bool, Error> {
        let mut statement =
            self.conn.prepare("SELECT acknowledged FROM recovery_ack WHERE vault_id = ?1")?;
        let mut rows = statement.query(rusqlite::params![vault_id.wire_bytes().as_slice()])?;
        match rows.next()? {
            Some(row) => Ok(row.get::<_, i64>(0)? == 1),
            None => Ok(false),
        }
    }
}
