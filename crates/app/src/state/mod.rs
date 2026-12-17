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
    pub envelope_revision: types::EnvelopeRevision,
}

pub(crate) struct CoreState {
    shared: Arc<Shared>,
    pub db: Database,
    pub rng: AppRng,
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
    pub applied: AppliedLog,
    pub sync_paused: bool,
    pub backup_behind: bool,
    pub flag_reasons: BTreeMap<NodeId, FlagReason>,
}

impl Deref for CoreState {
    type Target = Shared;

    fn deref(&self) -> &Shared {
        &self.shared
    }
}

pub(crate) struct Shared {
    pub config: AppConfig,
    pub settings: CoreSettings,
    pub factory: Option<Arc<dyn ProviderFactory>>,
    pub credstore: Arc<dyn CredStore>,
    pub clock: Arc<dyn Clock>,
    pub files: Arc<dyn LocalFiles>,
    pub browser: Arc<dyn Browser>,
    pub video_decoder: Option<Arc<dyn crate::ports::VideoFrameDecoder>>,
    pub global: Sender<GlobalEvent>,
    pub operations: Arc<OperationRegistry>,
    pub device_id: DeviceId,
    pub recovery_shared: Arc<AtomicU8>,
}

pub(crate) struct AppState {
    pub shared: Arc<Shared>,
    pub db: Database,
    pub rng: AppRng,
    pub mutable: tokio::sync::Mutex<CoreState>,
}

impl AppState {
    pub(crate) fn new(core: CoreState) -> Self {
        Self {
            shared: Arc::clone(&core.shared),
            db: core.db.clone(),
            rng: core.rng.clone(),
            mutable: tokio::sync::Mutex::new(core),
        }
    }

    pub(crate) fn transfer_context(&self) -> TransferContext {
        TransferContext {
            shared: Arc::clone(&self.shared),
            db: self.db.clone(),
            rng: self.rng.clone(),
        }
    }
}

pub(crate) type PendingKeyJournal = (types::RequestId, String, Vec<String>, Vec<String>);

#[derive(Clone)]
pub(crate) struct TransferContext {
    pub shared: Arc<Shared>,
    pub db: Database,
    pub rng: AppRng,
}

#[cfg(test)]
mod tests;
