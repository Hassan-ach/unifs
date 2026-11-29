//! Recovery-copy inspection helpers.

use std::collections::BTreeMap;

use unifs_crypto::{ContainerHeader, EnvelopeKeys, KeyPurpose};
use unifs_types::{LookupId, VaultId};
use unifs_vault::VaultObjectName;

use crate::commit::decode_limits;
use crate::error::AppError;
use crate::objects::VaultStore;
use crate::state::CoreState;

fn recovery_name(name: &str) -> Option<LookupId> {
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
    state: &CoreState,
    store: &VaultStore,
) -> Result<(), AppError> {
    let current = state.db.recovery_lookups()?;
    if current.is_empty() {
        return Ok(());
    }
    for object in store.list_recovery().await? {
        if let Ok(text) = std::str::from_utf8(&object.name) {
            if let Some(lookup) = recovery_name(text) {
                if !current.iter().any(|entry| entry == &lookup.to_lower_hex()) {
                    store.delete(&object).await?;
                }
            }
        }
    }
    Ok(())
}

pub(crate) async fn verify_recovery_keys_current(
    state: &mut CoreState,
    store: &VaultStore,
    keys: &EnvelopeKeys,
) -> Result<(), AppError> {
    for (name, object) in store.snapshots().await? {
        let bytes = store.download(&object).await?;
        let header = ContainerHeader::decode(&bytes)?;
        let vault_id = match state.vault_id {
            Some(vault_id) => vault_id,
            None => VaultId::from_uuid(uuid::Uuid::from_bytes(*header.binding_id().as_bytes())),
        };
        let key_version = header.key_version();
        let Ok(key) = keys.key_for_version(KeyPurpose::Vault, key_version) else {
            return Err(AppError::RecoveryCopyStale);
        };
        match unifs_vault::decode_snapshot(&name, key, vault_id, &bytes, &decode_limits(state)) {
            Ok(_) => return Ok(()),
            Err(_) => continue,
        }
    }
    Err(AppError::RecoveryCopyStale)
}
