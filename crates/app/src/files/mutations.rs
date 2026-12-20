use std::sync::Arc;

use protocol::CommandResult;
use provider_api::{CancelFlag, StorageProvider};
use storage::{delete_objects, DeletePartLocation, DeletePorts, DeleteRequest, Providers};
use support::RetryPolicy;
use types::{
    AccountId, EncryptionMode, KeyVersion, NodeId, NodeKind, NodeRecordPatch, NodeStatus, VaultOp,
};
use vfs::{MoveRequest, NewFolder, RenameRequest};

use crate::commit::{commit_ops, now};
use crate::error::AppError;
use crate::ids::new_uuid;
use crate::queries;
use crate::state::CoreState;
use crate::storage_adapters::{CancelRetry, CapturedCommit, DbStoragePorts};

use super::{encryption_default, providers, tree};

pub(crate) async fn create_folder(
    state: &mut CoreState,
    parent_id: NodeId,
    name: String,
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    let created_at = now(state)?;
    let node_id = NodeId::from_uuid(new_uuid(&mut state.rng)?);
    let mode = encryption_default(state)?;
    let current = tree(state)?;
    let created = current.create_folder(NewFolder {
        node_id,
        parent_id,
        name,
        created_at,
        modified_at: created_at,
        encryption_mode: mode,
        key_version: KeyVersion(1),
    })?;
    if !created.ops.is_empty() {
        commit_ops(state, created.ops).await?;
        crate::commit::after_commit(state).await;
    }
    let row = state.db.node(created.node_id)?.ok_or(AppError::NodeNotFound)?;
    Ok(CommandResult::FolderCreated { folder: queries::summary(state, &row)? })
}

pub(crate) async fn rename(
    state: &mut CoreState,
    node_id: NodeId,
    new_name: String,
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    let current = tree(state)?;
    let renamed = current.rename(RenameRequest {
        node_id,
        new_name: new_name.clone(),
        modified_at: now(state)?,
    })?;
    if !renamed.ops.is_empty() {
        commit_ops(state, renamed.ops).await?;
        crate::commit::after_commit(state).await;
    }
    Ok(CommandResult::Renamed { node_id, name: renamed.new_name })
}

pub(crate) async fn move_node(
    state: &mut CoreState,
    node_id: NodeId,
    new_parent_id: NodeId,
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    let current = tree(state)?;
    let moved =
        current.move_node(MoveRequest { node_id, new_parent_id, modified_at: now(state)? })?;
    if !moved.ops.is_empty() {
        commit_ops(state, moved.ops).await?;
        crate::commit::after_commit(state).await;
    }
    Ok(CommandResult::Moved { node_id, parent_id: new_parent_id })
}

pub(crate) async fn delete(
    state: &mut CoreState,
    request_id: types::RequestId,
    node_id: NodeId,
    cancel: &CancelFlag,
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    let current = tree(state)?;
    let subtree = current.delete_subtree(node_id)?;
    let mut mark = Vec::new();
    for id in &subtree.deleted {
        if let Some(row) = state.db.node(*id)? {
            if row.record.kind == NodeKind::File && row.record.status != NodeStatus::Deleting {
                mark.push(VaultOp::NodeUpdated {
                    node_id: *id,
                    patch: NodeRecordPatch {
                        status: Some(NodeStatus::Deleting),
                        ..NodeRecordPatch::default()
                    },
                });
            }
        }
    }
    if !mark.is_empty() {
        commit_ops(state, mark).await?;
        crate::commit::after_commit(state).await;
    }
    let provider_list = providers(state)?;
    let provider_refs: Vec<(AccountId, &dyn StorageProvider)> =
        provider_list.iter().map(|(id, provider)| (*id, provider.as_ref())).collect();
    let provider_port = Providers::new(provider_refs);
    let mut finished_journals = Vec::new();
    for id in &subtree.deleted {
        let Some(row) = state.db.node(*id)? else {
            continue;
        };
        if row.record.kind != NodeKind::File {
            continue;
        }
        let parts = state.db.parts(*id)?;
        if parts.is_empty() {
            continue;
        }
        let locations = parts
            .iter()
            .map(|part| DeletePartLocation {
                account_id: part.account_id,
                provider_object_id: part.provider_object_id.clone(),
            })
            .collect();
        let commit = CapturedCommit::default();
        let progress = storage::NoProgress;
        let retry = CancelRetry { cancel: cancel.clone() };
        let request = DeleteRequest {
            operation_id: crate::ids::operation_id(request_id, *id, 3),
            file_id: *id,
            parts: locations,
            retry_policy: RetryPolicy::from(&state.config),
            cancel,
        };
        let delete_result = {
            let storage = DbStoragePorts::new(state.db.clone(), Arc::clone(&state.clock));
            let ports = DeletePorts {
                journal: &storage,
                clock: state.clock.as_ref(),
                rng: &mut state.rng,
                commit: &commit,
                progress: &progress,
                retry: &retry,
            };
            delete_objects(request, ports, &provider_port).await
        };
        let outcome = delete_result.map_err(|error| match error {
            storage::Error::Cancelled => AppError::OperationCancelled,
            other => AppError::Storage(other),
        })?;
        finished_journals.push(outcome.journal);
    }
    let remove: Vec<VaultOp> =
        subtree.deleted.iter().map(|id| VaultOp::NodeDeleted { node_id: *id }).collect();
    commit_ops(state, remove).await?;
    crate::commit::after_commit(state).await;
    for mut journal in finished_journals {
        let storage = DbStoragePorts::new(state.db.clone(), Arc::clone(&state.clock));
        let at = state.clock.now()?;
        storage::finish_delete(&mut journal, &storage, at)?;
    }
    Ok(CommandResult::Deleted { node_id })
}

pub(crate) async fn set_encryption_default(
    state: &mut CoreState,
    mode: EncryptionMode,
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    let patch = types::StorageConfigPatch {
        encryption_default: Some(mode),
        ..types::StorageConfigPatch::default()
    };
    commit_ops(state, vec![VaultOp::ConfigChanged { patch }]).await?;
    crate::commit::after_commit(state).await;
    Ok(CommandResult::EncryptionDefaultSet { mode })
}
