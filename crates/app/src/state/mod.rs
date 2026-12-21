use std::collections::BTreeMap;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::atomic::AtomicU8;
use std::sync::Arc;

use async_broadcast::Sender;
use credstore::{CredStore, CredentialSlot};
use crypto::SecretBytes;
use db::Database;
use protocol::{FlagReason, GlobalEvent};
use provider_api::{LocationKind, ProviderFactory, ProviderObjectId, QuotaState, StorageProvider};
use support::{AppConfig, Clock};
use sync::AppliedLog;
use types::{AccountId, AccountRecord, DeviceId, NodeId, VaultId};
use vault::VaultState;

use crate::ops::OperationRegistry;
use crate::ports::{AppRng, Browser, LocalFiles};

mod credentials;
mod keys;
mod session;
mod startup;

pub(crate) use credentials::{credential_update_sink, switching_credential_sink};
pub(crate) use keys::KeyJournal;

pub(crate) struct CoreSettings {
    pub config: AppConfig,
    pub cache_dir: PathBuf,
    pub log_dir: PathBuf,
    pub password_at_launch: bool,
    pub config_warnings: Vec<String>,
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
    pub envelope_revision: types::EnvelopeRevision,
}

pub(crate) struct CoreState {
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
    pub remote_vault_present: Option<bool>,
    pub bootstrap_vault_id: VaultId,
    pub accounts: BTreeMap<AccountId, AccountRuntime>,
    pub pending: BTreeMap<AccountId, PendingAccount>,
    pub deferred: BTreeMap<AccountId, DeferredAccount>,
    pub pending_order: Vec<AccountId>,
    pub session: Option<VaultSession>,
    pub key_blob: Option<SecretBytes>,
    pub credstore_available: bool,
    pub recovery_shared: Arc<AtomicU8>,
    pub applied: AppliedLog,
    pub sync_paused: bool,
    pub rebuild_in_progress: bool,
    pub rotation_in_progress: bool,
    pub master_move_in_progress: bool,
    pub migration_in_progress: bool,
    pub backup_behind: bool,
    pub backup_due: bool,
    pub compaction_due: bool,
    pub flag_reasons: BTreeMap<NodeId, FlagReason>,
}

impl Deref for CoreState {
    type Target = CoreSettings;

    fn deref(&self) -> &CoreSettings {
        &self.settings
    }
}

pub(crate) type PendingKeyJournal = (types::RequestId, String, Vec<String>, Vec<String>);

#[derive(Clone)]
pub(crate) struct TransferContext {
    pub db: Database,
    pub rng: AppRng,
    pub clock: Arc<dyn Clock>,
    pub config: AppConfig,
}

impl CoreState {
    pub(crate) fn background_work_in_progress(&self) -> bool {
        self.rebuild_in_progress
            || self.rotation_in_progress
            || self.master_move_in_progress
            || self.migration_in_progress
    }

    pub(crate) fn transfer_context(&self) -> TransferContext {
        TransferContext {
            db: self.db.clone(),
            rng: self.rng.clone(),
            clock: Arc::clone(&self.clock),
            config: self.config.clone(),
        }
    }
}

#[cfg(test)]
mod tests;
