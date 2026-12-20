use std::sync::Arc;

use provider_api::CancelFlag;
use storage::{NoProgress, OperationId, Providers};
use types::VaultOp;

use crate::commit::commit_ops;
use crate::error::AppError;
use crate::ports::AppRng;
use crate::state::CoreState;
use crate::storage_adapters::{CancelRetry, CapturedCommit, DbStoragePorts};

pub(crate) struct DeleteRetry {
    operation_id: OperationId,
    providers: Vec<(types::AccountId, Arc<dyn provider_api::StorageProvider>)>,
    storage: DbStoragePorts,
    clock: Arc<dyn support::Clock>,
    rng: AppRng,
    retry_policy: support::RetryPolicy,
}

pub(crate) fn prepare(state: &CoreState, operation_id: OperationId) -> DeleteRetry {
    let providers = state
        .accounts
        .iter()
        .filter_map(|(account_id, runtime)| {
            runtime.provider.as_ref().map(|provider| (*account_id, Arc::clone(provider)))
        })
        .collect();
    DeleteRetry {
        operation_id,
        providers,
        storage: DbStoragePorts::new(state.db.clone(), Arc::clone(&state.clock)),
        clock: Arc::clone(&state.clock),
        rng: state.rng.clone(),
        retry_policy: support::RetryPolicy::from(&state.config),
    }
}

pub(crate) fn pending(state: &CoreState) -> Result<Vec<DeleteRetry>, AppError> {
    if state.session.is_none() {
        return Ok(Vec::new());
    }
    let entries = state.db.journal_entries(Some(db::JournalKind::Delete))?;
    Ok(entries
        .into_iter()
        .filter(|entry| entry.state == db::JournalState::Pending)
        .map(|entry| prepare(state, super::operation_from_request(entry.operation_id)))
        .collect())
}

pub(crate) async fn run(retry: &mut DeleteRetry) -> Result<storage::DeleteOutcome, AppError> {
    let provider_refs: Vec<(types::AccountId, &dyn provider_api::StorageProvider)> =
        retry.providers.iter().map(|(id, provider)| (*id, provider.as_ref())).collect();
    let providers = Providers::new(provider_refs);
    let commit = CapturedCommit::default();
    let cancel = CancelFlag::new();
    let retry_control = CancelRetry { cancel: cancel.clone() };
    let ports = storage::DeletePorts {
        journal: &retry.storage,
        clock: retry.clock.as_ref(),
        rng: &mut retry.rng,
        commit: &commit,
        progress: &NoProgress,
        retry: &retry_control,
    };
    Ok(storage::resume_delete(retry.operation_id, retry.retry_policy, &cancel, ports, &providers)
        .await?)
}

pub(crate) async fn finish(
    state: &mut CoreState,
    mut outcome: storage::DeleteOutcome,
) -> Result<(), AppError> {
    if state.db.node(outcome.file_id)?.is_some() {
        commit_ops(state, vec![VaultOp::NodeDeleted { node_id: outcome.file_id }]).await?;
        crate::commit::after_commit(state).await;
    }
    let at = state.clock.now()?;
    {
        let storage = DbStoragePorts::new(state.db.clone(), Arc::clone(&state.clock));
        storage::finish_delete(&mut outcome.journal, &storage, at)?;
    }
    Ok(())
}

pub(super) async fn resume_delete(
    state: &mut CoreState,
    operation_id: OperationId,
) -> Result<(), AppError> {
    let mut retry = prepare(state, operation_id);
    let outcome = run(&mut retry).await?;
    finish(state, outcome).await
}
