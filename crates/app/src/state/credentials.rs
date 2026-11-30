use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use credstore::{CredStore, CredentialSlot, SecretBytes as StoreSecret};
use db::Database;
use provider_api::{ProviderFactory, QuotaState, StorageProvider};
use types::{AccountId, AccountRecord, VaultId};

use crate::error::AppError;
pub(super) fn pending_quota(record: &AccountRecord) -> QuotaState {
    match (record.total_capacity_bytes, record.used_capacity_bytes) {
        (Some(total_bytes), Some(used_bytes)) => QuotaState::Finite { total_bytes, used_bytes },
        (Some(total_bytes), None) => QuotaState::Finite { total_bytes, used_bytes: 0 },
        (None, Some(used_bytes)) => QuotaState::Unknown { used_bytes: Some(used_bytes) },
        (None, None) => QuotaState::Unknown { used_bytes: None },
    }
}

pub(super) fn restore_provider(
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
) -> Arc<dyn provider_api::CredentialUpdate> {
    Arc::new(move |credentials: &[u8]| {
        let _guard = match lock.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        let slot = if active.load(Ordering::SeqCst) { target } else { source };
        let secret = StoreSecret::new(credentials.to_vec());
        credstore.store(&slot, &secret).map_err(|error| {
            tracing::warn!(code = error.code(), kind = ?error.kind(), "credential update could not be stored");
            provider_api::Error::transient()
        })
    })
}

pub(super) fn retry_stale_bootstrap_cleanup(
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

pub(super) enum PendingRestore {
    Ready(Arc<dyn StorageProvider>),
    Deferred,
}

pub(super) fn restore_pending_provider(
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
) -> Arc<dyn provider_api::CredentialUpdate> {
    Arc::new(move |credentials: &[u8]| {
        let secret = StoreSecret::new(credentials.to_vec());
        credstore.store(&slot, &secret).map_err(|error| {
            tracing::warn!(code = error.code(), kind = ?error.kind(), "credential update could not be stored");
            provider_api::Error::transient()
        })
    })
}
