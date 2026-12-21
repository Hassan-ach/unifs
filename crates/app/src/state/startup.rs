use std::collections::BTreeMap;
use std::sync::atomic::AtomicU8;
use std::sync::Arc;

use async_broadcast::Sender;
use credstore::{CredStore, CredentialSlot};
use db::Database;
use protocol::{GlobalEvent, VaultUnlockedEvent};
use provider_api::ProviderFactory;
use support::Clock;
use sync::AppliedLog;
use types::{DeviceId, EnvelopeRevision, KeyVersion, SnapshotPayload, VaultId};

use crate::error::AppError;
use crate::ids::new_uuid;
use crate::ops::OperationRegistry;
use crate::ports::{AppRng, Browser, LocalFiles};

use super::credentials::{
    pending_quota, restore_pending_provider, restore_provider, retry_stale_bootstrap_cleanup,
    PendingRestore,
};
use super::{
    AccountRuntime, CoreSettings, CoreState, DeferredAccount, LocationIds, PendingAccount,
    VaultSession,
};

impl CoreState {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        settings: CoreSettings,
        mut db: Database,
        factory: Option<Arc<dyn ProviderFactory>>,
        credstore: Arc<dyn CredStore>,
        clock: Arc<dyn Clock>,
        mut rng: AppRng,
        files: Arc<dyn LocalFiles>,
        browser: Arc<dyn Browser>,
        video_decoder: Option<Arc<dyn crate::ports::VideoFrameDecoder>>,
        global: Sender<GlobalEvent>,
        operations: Arc<OperationRegistry>,
        recovery_shared: Arc<AtomicU8>,
    ) -> Result<Self, AppError> {
        db.release_orphaned_reservations()?;
        let device_id = match db.device_id()? {
            Some(device) => device,
            None => DeviceId::from_uuid(new_uuid(&mut rng)?),
        };
        let vault_id = db.vault_id()?;
        let persisted_bootstrap = db.bootstrap_vault_id()?;
        let bootstrap_vault_id = match vault_id {
            Some(vault_id) => vault_id,
            None => persisted_bootstrap.unwrap_or(VaultId::from_uuid(new_uuid(&mut rng)?)),
        };
        let mut accounts = BTreeMap::new();
        let mut vault_restorable = BTreeMap::new();
        let mut pending = BTreeMap::new();
        let mut deferred = BTreeMap::new();
        let mut pending_order = Vec::new();
        if let Some(vault_id) = vault_id {
            for record in db.accounts()? {
                let account_id = record.account_id;
                let actual = CredentialSlot::oauth_account(vault_id, account_id);
                let primary = restore_provider(factory.as_ref(), &credstore, actual, actual);
                let primary_missing = matches!(&primary, Ok(None));
                let mut provider = match primary {
                    Ok(provider) => provider,
                    Err(error) => {
                        tracing::warn!(
                            code = error.code(),
                            %account_id,
                            "vault credential restore left an account disconnected"
                        );
                        None
                    }
                };
                if provider.is_none() && primary_missing {
                    if let Some(bootstrap_id) = persisted_bootstrap {
                        if bootstrap_id != vault_id {
                            let source = CredentialSlot::oauth_account(bootstrap_id, account_id);
                            match restore_provider(factory.as_ref(), &credstore, source, actual) {
                                Ok(restored @ Some(_)) => provider = restored,
                                Ok(None) => {}
                                Err(error) => tracing::warn!(
                                    code = error.code(),
                                    %account_id,
                                    "bootstrap credential restore left an account disconnected"
                                ),
                            }
                        }
                    }
                }
                vault_restorable.insert(account_id, provider.is_some());
                accounts.insert(
                    account_id,
                    AccountRuntime { record, provider, locations: LocationIds::default() },
                );
            }
        } else {
            let records = db.accounts()?;
            for record in records {
                let account_id = record.account_id;
                let slot = CredentialSlot::oauth_account(bootstrap_vault_id, account_id);
                match restore_pending_provider(factory.as_ref(), &credstore, slot) {
                    Ok(PendingRestore::Ready(provider)) => {
                        pending.insert(
                            account_id,
                            PendingAccount {
                                display_identifier: record.display_identifier.clone(),
                                provider,
                                quota: pending_quota(&record),
                                locations: LocationIds::default(),
                            },
                        );
                        pending_order.push(account_id);
                    }
                    Ok(PendingRestore::Deferred) => {
                        tracing::warn!(
                            %account_id,
                            "a pending account is unavailable until its provider can be restored"
                        );
                        deferred.insert(
                            account_id,
                            DeferredAccount {
                                display_identifier: record.display_identifier.clone(),
                                quota: pending_quota(&record),
                                slot,
                            },
                        );
                    }
                    Err(error) => {
                        tracing::warn!(
                            code = error.code(),
                            %account_id,
                            "a pending account could not be restored and was kept"
                        );
                        deferred.insert(
                            account_id,
                            DeferredAccount {
                                display_identifier: record.display_identifier.clone(),
                                quota: pending_quota(&record),
                                slot,
                            },
                        );
                    }
                }
            }
        }
        retry_stale_bootstrap_cleanup(
            &mut db,
            &credstore,
            vault_id,
            persisted_bootstrap,
            &vault_restorable,
        )?;
        let credstore_available = credstore.probe().is_ok();
        if settings.password_at_launch {
            if let Some(vault_id) = vault_id {
                if credstore.delete(&CredentialSlot::vault_keys(vault_id)).is_err() {
                    tracing::warn!("the stored key blob could not be removed");
                }
            }
        }
        let mut state = Self {
            settings,
            db,
            factory,
            credstore,
            clock,
            rng,
            files,
            browser,
            video_decoder,
            global,
            operations,
            device_id,
            vault_id,
            remote_vault_present: None,
            bootstrap_vault_id,
            accounts,
            pending,
            deferred,
            pending_order,
            session: None,
            key_blob: None,
            credstore_available,
            recovery_shared,
            applied: AppliedLog::empty(),
            sync_paused: false,
            rebuild_in_progress: false,
            rotation_in_progress: false,
            master_move_in_progress: false,
            migration_in_progress: false,
            backup_behind: false,
            backup_due: false,
            compaction_due: false,
            flag_reasons: BTreeMap::new(),
        };
        state.restore_launch_session();
        Ok(state)
    }
}

impl CoreState {
    pub(super) fn try_restore_launch_session(&mut self, vault_id: VaultId) -> Result<(), AppError> {
        let keys = self.load_keys()?;
        let projection = self.db.projection()?;
        let config = projection.storage_config.ok_or(AppError::VaultLocked)?;
        let key_version = keys
            .vault_keys()
            .iter()
            .map(|key| key.version().0)
            .max()
            .map(KeyVersion)
            .ok_or(AppError::VaultLocked)?;
        let revision = projection.local_revision;
        let snapshot = SnapshotPayload {
            vault_id,
            format_version: config.vault_format_version,
            revision,
            vault_key_version: key_version,
            created_at: self.clock.now()?,
            accounts: projection.accounts,
            nodes: projection.nodes.into_iter().map(|row| row.record).collect(),
            parts: projection.parts,
            storage_config: config,
            pending_ops: projection.pending_ops,
        };
        let state = vault::VaultState::from_snapshot(snapshot)?;
        let envelope_revision =
            self.db.sync_state()?.envelope_revision.unwrap_or(EnvelopeRevision(1));
        let recovery = u8::try_from(self.db.recovery_lookups()?.len()).unwrap_or(0);
        self.session = Some(VaultSession { state, envelope_revision });
        self.applied = AppliedLog::new(revision, BTreeMap::new())?;
        self.set_recovery_present(recovery);
        let _ =
            self.global.try_broadcast(GlobalEvent::VaultUnlocked(VaultUnlockedEvent { vault_id }));
        Ok(())
    }
}
