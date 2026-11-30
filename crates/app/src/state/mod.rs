use std::collections::BTreeMap;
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

pub(crate) type PendingKeyJournal = (types::RequestId, String, Vec<String>, Vec<String>);

#[cfg(test)]
mod tests {
    use super::*;
    use credstore::{CredStoreOperation, MemoryCredStore};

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
