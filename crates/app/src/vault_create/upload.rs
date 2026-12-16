use crypto::{derive_recovery_lookup, seal_recovery_copy, EnvelopeKeys, RecoveryKey};
use types::AccountId;
use vault::SnapshotObjectName;

use crate::error::AppError;
use crate::objects::VaultStore;
use crate::ports::AppRng;
use crate::state::CoreState;

use super::FreshVaultUpload;

fn log_create_step(step: &'static str, error: AppError) -> AppError {
    tracing::warn!(step, code = error.code(), "create_vault.step_failed");
    error
}

pub(crate) async fn ensure_empty_vault_location(store: &VaultStore) -> Result<(), AppError> {
    if !store.list_vault().await.map_err(|error| log_create_step("list_vault", error))?.is_empty()
        || !store
            .list_recovery()
            .await
            .map_err(|error| log_create_step("list_recovery", error))?
            .is_empty()
    {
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
        let object = store
            .upload_vault_object(envelope_name, envelope)
            .await
            .map_err(|error| log_create_step("upload_envelope", error))?;
        vault_objects.push(object);
        for key in recovery {
            let lookup = derive_recovery_lookup(key)?;
            let copy = seal_recovery_copy(keys, key, rng)?;
            let object = store
                .upload_recovery_object(&lookup.to_lower_hex(), &copy)
                .await
                .map_err(|error| log_create_step("upload_recovery", error))?;
            recovery_objects.push(object);
            lookups.push(lookup.to_lower_hex());
        }
        let object = store
            .upload_vault_object(&snapshot_name.to_string(), snapshot_bytes)
            .await
            .map_err(|error| log_create_step("upload_snapshot", error))?;
        vault_objects.push(object);
        Ok(())
    }
    .await;
    if let Err(error) = outcome {
        for object in &vault_objects {
            if let Err(delete_error) = store.delete(object).await {
                tracing::warn!(
                    error = %error,
                    delete_error = %delete_error,
                    "failed to delete vault object after upload failure"
                );
            }
        }
        for object in &recovery_objects {
            if let Err(delete_error) = store.delete(object).await {
                tracing::warn!(
                    error = %error,
                    delete_error = %delete_error,
                    "failed to delete recovery object after upload failure"
                );
            }
        }
        return Err(error);
    }
    Ok((lookups, vault_objects, recovery_objects))
}

pub(crate) async fn open_fresh_vault_store(
    state: &mut CoreState,
    master: AccountId,
) -> Result<VaultStore, AppError> {
    let provider = state.provider(master)?;
    let vault_location = state
        .ensure_location(master, provider_api::LocationKind::Vault)
        .await
        .map_err(|error| log_create_step("ensure_vault_location", error))?;
    let recovery_location = state
        .ensure_location(master, provider_api::LocationKind::Recovery)
        .await
        .map_err(|error| log_create_step("ensure_recovery_location", error))?;
    Ok(VaultStore {
        provider,
        vault_location,
        recovery_location,
        max_object_bytes: crate::commit::object_limit(state),
    })
}
