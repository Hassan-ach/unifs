use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use async_broadcast::Sender;
use unifs_credstore::{CredStore, CredentialSlot, SecretBytes as StoreSecret};
use unifs_crypto::{decode_keys_blob, encode_keys_blob, EnvelopeKeys, SecretBytes};
use unifs_db::Database;
use unifs_protocol::{FlagReason, GlobalEvent, SessionState, VaultUnlockedEvent};
use unifs_provider_api::{
    LocationKind, ProviderFactory, ProviderObjectId, QuotaState, StorageProvider,
};
use unifs_support::{AppConfig, Clock};
use unifs_sync::AppliedLog;
use unifs_types::{
    AccountId, AccountRecord, DeviceId, EnvelopeRevision, KeyVersion, NodeId, SnapshotPayload,
    VaultId,
};
use unifs_vault::VaultState;

use crate::error::AppError;
use crate::ids::new_uuid;
use crate::ops::OperationRegistry;
use crate::ports::{AppRng, Browser, LocalFiles};

fn pending_quota(record: &AccountRecord) -> QuotaState {
    match (record.total_capacity_bytes, record.used_capacity_bytes) {
        (Some(total_bytes), Some(used_bytes)) => QuotaState::Finite { total_bytes, used_bytes },
        (Some(total_bytes), None) => QuotaState::Finite { total_bytes, used_bytes: 0 },
        (None, Some(used_bytes)) => QuotaState::Unknown { used_bytes: Some(used_bytes) },
        (None, None) => QuotaState::Unknown { used_bytes: None },
    }
}

fn restore_provider(
    factory: Option<&Arc<dyn ProviderFactory>>,
    credstore: &Arc<dyn CredStore>,
    source: CredentialSlot,
    actual: CredentialSlot,
) -> Result<Option<Arc<dyn StorageProvider>>, AppError> {
    let Some(bytes) = credstore.load(&source)? else {
        return Ok(None);
    };
    let Some(factory) = factory else {
        return Ok(None);
    };
    if source == actual {
        let update = credential_update_sink(Arc::clone(credstore), actual);
        let provider = factory.restore_with_credential_update(bytes.as_bytes(), Some(update))?;
        return Ok(Some(Arc::<dyn StorageProvider>::from(provider)));
    }
    let active = Arc::new(AtomicBool::new(false));
    let lock = Arc::new(Mutex::new(()));
    let sink = switching_credential_sink(
        Arc::clone(credstore),
        source,
        actual,
        Arc::clone(&active),
        Arc::clone(&lock),
    );
    let provider = factory.restore_with_credential_update(bytes.as_bytes(), Some(sink))?;
    let guard = match lock.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let Some(current) = credstore.load(&source)? else {
        return Err(AppError::CredentialMissing);
    };
    credstore.store(&actual, &current)?;
    active.store(true, Ordering::SeqCst);
    if let Err(error) = credstore.delete(&source) {
        tracing::warn!(code = error.code(), "a bootstrap credential could not be removed");
    }
    drop(guard);
    Ok(Some(Arc::<dyn StorageProvider>::from(provider)))
}

pub(crate) fn switching_credential_sink(
    credstore: Arc<dyn CredStore>,
    source: CredentialSlot,
    target: CredentialSlot,
    active: Arc<AtomicBool>,
    lock: Arc<Mutex<()>>,
) -> Arc<dyn unifs_provider_api::CredentialUpdate> {
    Arc::new(move |credentials: &[u8]| {
        let _guard = match lock.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        let slot = if active.load(Ordering::SeqCst) { target } else { source };
        let secret = StoreSecret::new(credentials.to_vec());
        credstore.store(&slot, &secret).map_err(|error| {
            tracing::warn!(code = error.code(), kind = ?error.kind(), "credential update could not be stored");
            unifs_provider_api::Error::transient()
        })
    })
}

fn retry_stale_bootstrap_cleanup(
    db: &mut Database,
    credstore: &Arc<dyn CredStore>,
    vault_id: Option<VaultId>,
    persisted_bootstrap: Option<VaultId>,
    restorable: &BTreeMap<AccountId, bool>,
) -> Result<(), AppError> {
    let (Some(vault_id), Some(bootstrap)) = (vault_id, persisted_bootstrap) else {
        return Ok(());
    };
    if bootstrap == vault_id {
        return Ok(());
    }
    let mut stale_remains = false;
    for (account_id, restored) in restorable {
        if !*restored {
            stale_remains = true;
            continue;
        }
        let source = CredentialSlot::oauth_account(bootstrap, *account_id);
        match credstore.load(&source) {
            Ok(None) => {}
            Ok(Some(_)) => {
                if let Err(error) = credstore.delete(&source) {
                    tracing::warn!(
                        code = error.code(),
                        %account_id,
                        "a stale bootstrap credential could not be cleaned up on restart"
                    );
                    stale_remains = true;
                }
            }
            Err(error) => {
                tracing::warn!(
                    code = error.code(),
                    %account_id,
                    "a stale bootstrap credential could not be checked on restart"
                );
                stale_remains = true;
            }
        }
    }
    if !stale_remains {
        if let Err(error) = db.clear_bootstrap_vault_id() {
            tracing::warn!(code = error.code(), "the bootstrap vault id could not be cleared");
        }
    }
    Ok(())
}

enum PendingRestore {
    Ready(Arc<dyn StorageProvider>),
    Deferred,
}

fn restore_pending_provider(
    factory: Option<&Arc<dyn ProviderFactory>>,
    credstore: &Arc<dyn CredStore>,
    slot: CredentialSlot,
) -> Result<PendingRestore, AppError> {
    let Some(bytes) = credstore.load(&slot)? else {
        return Ok(PendingRestore::Deferred);
    };
    let Some(factory) = factory else {
        return Ok(PendingRestore::Deferred);
    };
    let update = credential_update_sink(Arc::clone(credstore), slot);
    match factory.restore_with_credential_update(bytes.as_bytes(), Some(update)) {
        Ok(provider) => Ok(PendingRestore::Ready(Arc::<dyn StorageProvider>::from(provider))),
        Err(error) => {
            tracing::warn!(code = error.code(), "a pending credential could not be restored");
            Ok(PendingRestore::Deferred)
        }
    }
}

pub(crate) fn credential_update_sink(
    credstore: Arc<dyn CredStore>,
    slot: CredentialSlot,
) -> Arc<dyn unifs_provider_api::CredentialUpdate> {
    Arc::new(move |credentials: &[u8]| {
        let secret = StoreSecret::new(credentials.to_vec());
        credstore.store(&slot, &secret).map_err(|error| {
            tracing::warn!(code = error.code(), kind = ?error.kind(), "credential update could not be stored");
            unifs_provider_api::Error::transient()
        })
    })
}

pub(crate) struct CoreSettings {
    pub config: AppConfig,
    pub cache_dir: PathBuf,
    pub password_at_launch: bool,
}

#[derive(Clone, Default)]
pub(crate) struct LocationIds {
    data: Option<ProviderObjectId>,
    vault: Option<ProviderObjectId>,
    recovery: Option<ProviderObjectId>,
}

impl LocationIds {
    pub(crate) fn get(&self, kind: LocationKind) -> Option<ProviderObjectId> {
        match kind {
            LocationKind::Data => self.data.clone(),
            LocationKind::Vault => self.vault.clone(),
            LocationKind::Recovery => self.recovery.clone(),
        }
    }

    pub(crate) fn set(&mut self, kind: LocationKind, id: ProviderObjectId) {
        match kind {
            LocationKind::Data => self.data = Some(id),
            LocationKind::Vault => self.vault = Some(id),
            LocationKind::Recovery => self.recovery = Some(id),
        }
    }
}

pub(crate) struct AccountRuntime {
    pub record: AccountRecord,
    pub provider: Option<Arc<dyn StorageProvider>>,
    pub locations: LocationIds,
}

#[derive(Clone)]
pub(crate) struct PendingAccount {
    pub display_identifier: String,
    pub provider: Arc<dyn StorageProvider>,
    pub quota: QuotaState,
    pub locations: LocationIds,
}

#[derive(Clone)]
pub(crate) struct DeferredAccount {
    pub display_identifier: String,
    pub quota: QuotaState,
    pub slot: CredentialSlot,
}

pub(crate) struct VaultSession {
    pub state: VaultState,
    pub envelope_revision: unifs_types::EnvelopeRevision,
}

pub(crate) struct CoreState {
    pub config: AppConfig,
    pub settings: CoreSettings,
    pub db: Database,
    pub factory: Option<Arc<dyn ProviderFactory>>,
    pub credstore: Arc<dyn CredStore>,
    pub clock: Arc<dyn Clock>,
    pub rng: AppRng,
    pub files: Arc<dyn LocalFiles>,
    pub browser: Arc<dyn Browser>,
    pub video_decoder: Option<Arc<dyn crate::ports::VideoFrameDecoder>>,
    pub global: Sender<GlobalEvent>,
    pub operations: Arc<OperationRegistry>,
    pub device_id: DeviceId,
    pub vault_id: Option<VaultId>,
    pub bootstrap_vault_id: VaultId,
    pub accounts: BTreeMap<AccountId, AccountRuntime>,
    pub pending: BTreeMap<AccountId, PendingAccount>,
    pub deferred: BTreeMap<AccountId, DeferredAccount>,
    pub pending_order: Vec<AccountId>,
    pub session: Option<VaultSession>,
    pub key_blob: Option<SecretBytes>,
    pub credstore_available: bool,
    pub recovery_present: u8,
    pub recovery_shared: Arc<AtomicU8>,
    pub applied: AppliedLog,
    pub sync_paused: bool,
    pub backup_behind: bool,
    pub flag_reasons: BTreeMap<NodeId, FlagReason>,
}

pub(crate) type PendingKeyJournal = (unifs_types::RequestId, String, Vec<String>, Vec<String>);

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
            config: settings.config.clone(),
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
            bootstrap_vault_id,
            accounts,
            pending,
            deferred,
            pending_order,
            session: None,
            key_blob: None,
            credstore_available,
            recovery_present: 0,
            recovery_shared,
            applied: AppliedLog::empty(),
            sync_paused: false,
            backup_behind: false,
            flag_reasons: BTreeMap::new(),
        };
        state.restore_launch_session();
        Ok(state)
    }

    pub(crate) fn bus_session_state(&self) -> SessionState {
        if self.session.is_some() {
            SessionState::Unlocked
        } else if self.vault_id.is_some() {
            SessionState::Locked
        } else {
            SessionState::NoVault
        }
    }

    pub(crate) fn restore_launch_session(&mut self) {
        if self.settings.password_at_launch {
            return;
        }
        let Some(vault_id) = self.vault_id else {
            return;
        };
        if let Err(error) = self.try_restore_launch_session(vault_id) {
            tracing::warn!(code = error.code(), "launch session restore left the vault locked");
            self.session = None;
            self.key_blob = None;
        }
    }

    fn try_restore_launch_session(&mut self, vault_id: VaultId) -> Result<(), AppError> {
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
        let state = unifs_vault::VaultState::from_snapshot(snapshot)?;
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

    pub(crate) fn set_recovery_present(&mut self, count: u8) {
        self.recovery_present = count;
        self.recovery_shared.store(count, Ordering::Relaxed);
    }

    pub(crate) fn restore_deferred(&mut self) -> Result<(), AppError> {
        if self.deferred.is_empty() {
            return Ok(());
        }
        let ids: Vec<_> = self.deferred.keys().copied().collect();
        let factory = self.factory.as_ref().ok_or(AppError::GdriveNotConfigured)?;
        let mut staged = Vec::new();
        let mut first_error = None;
        for account_id in ids {
            let Some(deferred) = self.deferred.get(&account_id).cloned() else {
                continue;
            };
            let bytes = match self.credstore.load(&deferred.slot) {
                Ok(Some(bytes)) => bytes,
                Ok(None) => {
                    tracing::warn!(
                        code = AppError::CredentialMissing.code(),
                        %account_id,
                        "a deferred account could not be restored and was kept"
                    );
                    first_error.get_or_insert(AppError::CredentialMissing);
                    continue;
                }
                Err(error) => {
                    tracing::warn!(
                        code = error.code(),
                        %account_id,
                        "a deferred account could not be restored and was kept"
                    );
                    first_error.get_or_insert(AppError::from(error));
                    continue;
                }
            };
            let update = credential_update_sink(Arc::clone(&self.credstore), deferred.slot);
            let provider =
                match factory.restore_with_credential_update(bytes.as_bytes(), Some(update)) {
                    Ok(provider) => provider,
                    Err(error) => {
                        tracing::warn!(
                            code = error.code(),
                            %account_id,
                            "a deferred account could not be restored and was kept"
                        );
                        first_error.get_or_insert(AppError::from(error));
                        continue;
                    }
                };
            staged.push((
                account_id,
                PendingAccount {
                    display_identifier: deferred.display_identifier,
                    provider: Arc::<dyn StorageProvider>::from(provider),
                    quota: deferred.quota,
                    locations: LocationIds::default(),
                },
            ));
        }
        for (account_id, pending) in staged {
            if !self.pending_order.contains(&account_id) {
                self.pending_order.push(account_id);
            }
            self.pending.insert(account_id, pending);
            self.deferred.remove(&account_id);
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    pub(crate) fn credential_updater(
        &self,
        slot: CredentialSlot,
    ) -> Arc<dyn unifs_provider_api::CredentialUpdate> {
        credential_update_sink(Arc::clone(&self.credstore), slot)
    }

    pub(crate) fn context_vault_id(&self) -> Option<VaultId> {
        self.session.as_ref().map(|session| session.state.vault_id()).or(self.vault_id)
    }

    pub(crate) fn session_state(&self) -> Result<&VaultState, AppError> {
        self.session.as_ref().map(|session| &session.state).ok_or(AppError::VaultLocked)
    }

    pub(crate) fn master_account_id(&self) -> Result<AccountId, AppError> {
        if let Some(session) = &self.session {
            if let Some(account) = session
                .state
                .accounts()
                .values()
                .find(|record| record.role == unifs_types::AccountRole::Master)
            {
                return Ok(account.account_id);
            }
        }
        if let Ok(records) = self.db.accounts() {
            if let Some(account) =
                records.into_iter().find(|record| record.role == unifs_types::AccountRole::Master)
            {
                return Ok(account.account_id);
            }
        }
        self.pending
            .keys()
            .next()
            .copied()
            .or_else(|| self.accounts.keys().next().copied())
            .ok_or(AppError::MasterMissing)
    }

    pub(crate) fn provider(
        &self,
        account_id: AccountId,
    ) -> Result<Arc<dyn StorageProvider>, AppError> {
        if let Some(runtime) = self.accounts.get(&account_id) {
            if runtime.record.status != unifs_types::AccountStatus::Active {
                return Err(AppError::AccountNotFound);
            }
            if let Some(provider) = &runtime.provider {
                return Ok(Arc::clone(provider));
            }
            return Err(AppError::CredentialMissing);
        }
        if let Some(pending) = self.pending.get(&account_id) {
            return Ok(Arc::clone(&pending.provider));
        }
        if self.deferred.contains_key(&account_id) {
            return Err(AppError::CredentialMissing);
        }
        Err(AppError::AccountNotFound)
    }

    pub(crate) async fn ensure_location(
        &mut self,
        account_id: AccountId,
        kind: LocationKind,
    ) -> Result<ProviderObjectId, AppError> {
        if let Some(runtime) = self.accounts.get(&account_id) {
            if let Some(id) = runtime.locations.get(kind) {
                return Ok(id);
            }
        }
        if let Some(pending) = self.pending.get(&account_id) {
            if let Some(id) = pending.locations.get(kind) {
                return Ok(id);
            }
        }
        let provider = self.provider(account_id)?;
        let id = provider.ensure_location(kind).await?;
        if let Some(runtime) = self.accounts.get_mut(&account_id) {
            runtime.locations.set(kind, id.clone());
        } else if let Some(pending) = self.pending.get_mut(&account_id) {
            pending.locations.set(kind, id.clone());
        }
        Ok(id)
    }

    pub(crate) fn key_slot(&self) -> CredentialSlot {
        let vault_id = self.session.as_ref().map(|session| session.state.vault_id());
        CredentialSlot::vault_keys(vault_id.or(self.vault_id).unwrap_or(self.bootstrap_vault_id))
    }

    pub(crate) fn save_keys(&mut self, keys: &EnvelopeKeys) -> Result<(), AppError> {
        let blob = encode_keys_blob(keys)?;
        if self.settings.password_at_launch {
            if self.credstore.delete(&self.key_slot()).is_err() {
                tracing::warn!("the stored key blob could not be removed");
            }
        } else {
            let store_blob = StoreSecret::new(blob.expose().to_vec());
            match self.credstore.store(&self.key_slot(), &store_blob) {
                Ok(()) => self.credstore_available = true,
                Err(_) => self.credstore_available = false,
            }
        }
        self.key_blob = Some(blob);
        Ok(())
    }

    pub(crate) fn persist_key_journal(
        &mut self,
        operation_id: unifs_types::RequestId,
        kind: unifs_db::JournalKind,
        state: &str,
        lookup_ids: &[String],
    ) -> Result<(), AppError> {
        self.persist_key_journal_with_previous(operation_id, kind, state, lookup_ids, &[])
    }

    pub(crate) fn persist_key_journal_with_previous(
        &mut self,
        operation_id: unifs_types::RequestId,
        kind: unifs_db::JournalKind,
        state: &str,
        lookup_ids: &[String],
        previous_lookup_ids: &[String],
    ) -> Result<(), AppError> {
        let payload = crate::journal_codec::encode_key_journal_with_previous(
            state,
            lookup_ids,
            previous_lookup_ids,
        )?;
        let now = self.clock.now()?;
        match self.db.journal_entry(operation_id)? {
            Some(entry) => {
                let at =
                    if now.unix_ms < entry.updated_at.unix_ms { entry.updated_at } else { now };
                self.db.update_journal_payload(operation_id, &payload, at)?;
            }
            None => self.db.append_journal(operation_id, kind, &payload, now)?,
        }
        Ok(())
    }

    pub(crate) fn finish_key_journal(
        &mut self,
        operation_id: unifs_types::RequestId,
        kind: unifs_db::JournalKind,
        state: &str,
        lookup_ids: &[String],
    ) -> Result<(), AppError> {
        let payload = crate::journal_codec::encode_key_journal(state, lookup_ids)?;
        let now = self.clock.now()?;
        let at = match self.db.journal_entry(operation_id)? {
            Some(entry) => {
                let at =
                    if now.unix_ms < entry.updated_at.unix_ms { entry.updated_at } else { now };
                self.db.update_journal_payload(operation_id, &payload, at)?;
                at
            }
            None => {
                self.db.append_journal(operation_id, kind, &payload, now)?;
                now
            }
        };
        self.db.mark_journal_applied(operation_id, at)?;
        Ok(())
    }

    pub(crate) fn pending_key_journal(
        &self,
        kind: unifs_db::JournalKind,
    ) -> Result<Option<(unifs_types::RequestId, String, Vec<String>)>, AppError> {
        Ok(self
            .pending_key_journal_full(kind)?
            .map(|(request, state, lookups, _)| (request, state, lookups)))
    }

    pub(crate) fn pending_key_journal_full(
        &self,
        kind: unifs_db::JournalKind,
    ) -> Result<Option<PendingKeyJournal>, AppError> {
        for entry in self.db.journal_entries(Some(kind))? {
            if entry.state == unifs_db::JournalState::Pending {
                let (state, lookups, previous) =
                    crate::journal_codec::decode_key_journal_full(&entry.payload)?;
                return Ok(Some((entry.operation_id, state, lookups, previous)));
            }
        }
        Ok(None)
    }

    pub(crate) fn load_keys(&self) -> Result<EnvelopeKeys, AppError> {
        if self.credstore_available && !self.settings.password_at_launch {
            if let Ok(Some(bytes)) = self.credstore.load(&self.key_slot()) {
                return decode_keys_blob(bytes.as_bytes()).map_err(AppError::Crypto);
            }
        }
        let blob = self.key_blob.as_ref().ok_or(AppError::VaultLocked)?;
        decode_keys_blob(blob.expose()).map_err(AppError::Crypto)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unifs_credstore::{CredStoreOperation, MemoryCredStore};

    fn slot() -> CredentialSlot {
        CredentialSlot::vault_keys(
            VaultId::parse_str("33333333-3333-4333-8333-333333333333").expect("vault"),
        )
    }

    #[test]
    fn the_update_sink_persists_rotated_credentials() {
        let store = Arc::new(MemoryCredStore::new());
        let sink = credential_update_sink(Arc::clone(&store) as Arc<dyn CredStore>, slot());
        sink.update(b"rotated credentials").expect("persist");
        let loaded = store.load(&slot()).expect("load").expect("stored");
        assert_eq!(loaded.as_bytes(), b"rotated credentials");
    }

    #[test]
    fn a_store_failure_is_surfaced() {
        let store = Arc::new(MemoryCredStore::new().with_fault(CredStoreOperation::Store));
        let sink = credential_update_sink(store as Arc<dyn CredStore>, slot());
        let error = sink.update(b"rotated credentials").expect_err("store failure");
        assert_eq!(error.code(), "provider.transient");
    }
}
