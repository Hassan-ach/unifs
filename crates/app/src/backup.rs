use types::{AccountId, AccountRole};
use vault::{plan_mirror, VaultObjectKind, VaultObjectName};

use crate::commit::load_store;
use crate::error::AppError;
use crate::objects::VaultStore;
use crate::state::CoreState;

fn backup_account(state: &CoreState) -> Option<AccountId> {
    state
        .accounts
        .iter()
        .find(|(_, runtime)| runtime.record.role == AccountRole::Backup)
        .map(|(id, _)| *id)
}

pub(crate) async fn store(state: &mut CoreState) -> Option<VaultStore> {
    let account_id = backup_account(state)?;
    let provider = match state.provider(account_id) {
        Ok(provider) => provider,
        Err(error) => {
            tracing::warn!(code = error.code(), "the backup provider is unavailable");
            return None;
        }
    };
    let vault_location =
        match state.ensure_location(account_id, provider_api::LocationKind::Vault).await {
            Ok(location) => location,
            Err(error) => {
                tracing::warn!(code = error.code(), "the backup vault location is unavailable");
                return None;
            }
        };
    let recovery_location =
        match state.ensure_location(account_id, provider_api::LocationKind::Recovery).await {
            Ok(location) => location,
            Err(error) => {
                tracing::warn!(code = error.code(), "the backup recovery location is unavailable");
                return None;
            }
        };
    Some(VaultStore {
        provider,
        vault_location,
        recovery_location,
        max_object_bytes: crate::commit::object_limit(state),
    })
}

async fn find(
    store: &VaultStore,
    name: &VaultObjectName,
    recovery: bool,
) -> Result<Option<provider_api::ObjectInfo>, AppError> {
    let text = name.to_string();
    let object =
        provider_api::ObjectName::from_bytes(text.as_bytes()).map_err(AppError::Provider)?;
    let location = if recovery { &store.recovery_location } else { &store.vault_location };
    Ok(store.provider.find_by_name(location, &object).await?.into_iter().next())
}

async fn names(store: &VaultStore, recovery: bool) -> Result<Vec<VaultObjectName>, AppError> {
    let objects = if recovery { store.list_recovery().await? } else { store.list_vault().await? };
    Ok(objects
        .into_iter()
        .filter_map(|object| {
            std::str::from_utf8(&object.name)
                .ok()
                .and_then(|text| VaultObjectName::parse(text).ok())
        })
        .filter(|name| {
            if recovery {
                name.kind() == VaultObjectKind::RecoveryCopy
            } else {
                name.kind() != VaultObjectKind::RecoveryCopy
            }
        })
        .collect())
}

async fn mirror_location(
    master: &VaultStore,
    backup: &VaultStore,
    recovery: bool,
) -> Result<(), AppError> {
    let master_names = names(master, recovery).await?;
    let backup_names = names(backup, recovery).await?;
    let plan = plan_mirror(&master_names, &backup_names);
    for name in plan.copy() {
        let Some(source) = find(master, name, recovery).await? else {
            continue;
        };
        let bytes = master.download(&source).await?;
        if recovery {
            backup.upload_recovery_object(&name.to_string(), &bytes).await?;
        } else {
            backup.upload_vault_object(&name.to_string(), &bytes).await?;
        }
    }
    for name in plan.delete() {
        if let Some(object) = find(backup, name, recovery).await? {
            backup.delete(&object).await?;
        }
    }
    Ok(())
}

pub(crate) struct MirrorPlan {
    master: VaultStore,
    backup: VaultStore,
}

pub(crate) async fn prepare(state: &mut CoreState) -> Result<Option<MirrorPlan>, AppError> {
    let has_backup = backup_account(state).is_some();
    let Some(backup) = store(state).await else {
        state.backup_behind = has_backup;
        return Ok(None);
    };
    let master = load_store(state).await?;
    Ok(Some(MirrorPlan { master, backup }))
}

pub(crate) async fn run(plan: &MirrorPlan) -> Result<(), AppError> {
    mirror_location(&plan.master, &plan.backup, false).await?;
    mirror_location(&plan.master, &plan.backup, true).await
}

pub(crate) fn finish(state: &mut CoreState, result: &Result<(), AppError>) {
    state.backup_behind = result.is_err();
}
