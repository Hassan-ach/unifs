//! Fresh vault object preparation and upload.

use unifs_crypto::{derive_recovery_lookup, seal_recovery_copy, EnvelopeKeys, RecoveryKey};
use unifs_provider_api::ObjectInfo;
use unifs_vault::SnapshotObjectName;

use crate::error::AppError;
use crate::objects::VaultStore;
use crate::ports::AppRng;

pub(crate) type FreshVaultUpload = (Vec<String>, Vec<ObjectInfo>, Vec<ObjectInfo>);

pub(crate) async fn ensure_empty_vault_location(store: &VaultStore) -> Result<(), AppError> {
    if !store.list_vault().await?.is_empty() || !store.list_recovery().await?.is_empty() {
        return Err(AppError::VaultExists);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn upload_fresh_vault(
    store: &VaultStore,
    envelope_name: &str,
    envelope: &[u8],
    keys: &EnvelopeKeys,
    recovery: &[RecoveryKey; 5],
    rng: &mut AppRng,
    snapshot_name: &SnapshotObjectName,
    snapshot_bytes: &[u8],
) -> Result<FreshVaultUpload, AppError> {
    let mut vault_objects = Vec::new();
    let mut recovery_objects = Vec::new();
    let mut lookups = Vec::new();
    let outcome: Result<(), AppError> = async {
        let object = store.upload_vault_object(envelope_name, envelope).await?;
        vault_objects.push(object);
        for key in recovery {
            let lookup = derive_recovery_lookup(key)?;
            let copy = seal_recovery_copy(keys, key, rng)?;
            let object = store.upload_recovery_object(&lookup.to_lower_hex(), &copy).await?;
            recovery_objects.push(object);
            lookups.push(lookup.to_lower_hex());
        }
        let object = store.upload_vault_object(&snapshot_name.to_string(), snapshot_bytes).await?;
        vault_objects.push(object);
        Ok(())
    }
    .await;
    if let Err(error) = outcome {
        for object in &vault_objects {
            let _ = store.delete(object).await;
        }
        for object in &recovery_objects {
            let _ = store.delete(object).await;
        }
        return Err(error);
    }
    Ok((lookups, vault_objects, recovery_objects))
}
