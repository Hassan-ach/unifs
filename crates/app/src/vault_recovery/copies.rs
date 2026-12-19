use std::collections::BTreeMap;

use crypto::{ContainerHeader, EnvelopeKeys, KeyPurpose};
use types::{LookupId, VaultId};
use vault::VaultObjectName;

use crate::error::AppError;
use crate::objects::VaultStore;
use crate::state::CoreState;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PrunePolicy {
    Required,
    BestEffort,
}

pub(super) fn recovery_name(name: &str) -> Option<LookupId> {
    match VaultObjectName::parse(name) {
        Ok(VaultObjectName::RecoveryCopy(lookup)) => Some(lookup),
        _ => None,
    }
}

pub(crate) async fn count_recovery(
    state: &mut CoreState,
    store: &VaultStore,
) -> Result<u8, AppError> {
    let current = state.db.recovery_lookups()?;
    let objects = store.list_recovery().await?;
    let mut lookups = BTreeMap::new();
    for object in objects {
        if let Ok(text) = std::str::from_utf8(&object.name) {
            if let Some(lookup) = recovery_name(text) {
                if current.is_empty() || current.iter().any(|entry| entry == &lookup.to_lower_hex())
                {
                    lookups.insert(lookup, ());
                }
            }
        }
    }
    let count = u8::try_from(lookups.len()).unwrap_or(u8::MAX);
    state.set_recovery_present(count);
    Ok(count)
}

pub(crate) async fn prune_stale_recovery(
    keep: &[String],
    stores: &[(&VaultStore, PrunePolicy)],
) -> Result<(), AppError> {
    if keep.is_empty() {
        return Ok(());
    }
    for (store, policy) in stores {
        let objects = match store.list_recovery().await {
            Ok(objects) => objects,
            Err(error) if *policy == PrunePolicy::BestEffort => {
                tracing::warn!(
                    code = error.code(),
                    "recovery copies could not be listed for pruning"
                );
                continue;
            }
            Err(error) => return Err(error),
        };
        for object in objects {
            let Ok(text) = std::str::from_utf8(&object.name) else {
                continue;
            };
            let Some(lookup) = recovery_name(text) else {
                continue;
            };
            if keep.iter().any(|entry| entry == &lookup.to_lower_hex()) {
                continue;
            }
            match store.delete(&object).await {
                Ok(()) => {}
                Err(error) if *policy == PrunePolicy::BestEffort => {
                    tracing::warn!(
                        code = error.code(),
                        "a stale recovery copy could not be deleted"
                    );
                }
                Err(error) => return Err(error),
            }
        }
    }
    Ok(())
}

pub(crate) async fn verify_recovery_keys_current(
    known_vault_id: Option<VaultId>,
    limits: &vault::DecodeLimits,
    store: &VaultStore,
    keys: &EnvelopeKeys,
) -> Result<(), AppError> {
    for (name, object) in store.snapshots().await? {
        let bytes = store.download(&object).await?;
        let header = ContainerHeader::decode(&bytes)?;
        let vault_id = match known_vault_id {
            Some(vault_id) => vault_id,
            None => VaultId::from_uuid(uuid::Uuid::from_bytes(*header.binding_id().as_bytes())),
        };
        let key_version = header.key_version();
        let Ok(key) = keys.key_for_version(KeyPurpose::Vault, key_version) else {
            return Err(AppError::RecoveryCopyStale);
        };
        match vault::decode_snapshot(&name, key, vault_id, &bytes, limits) {
            Ok(_) => return Ok(()),
            Err(_) => continue,
        }
    }
    Err(AppError::RecoveryCopyStale)
}
