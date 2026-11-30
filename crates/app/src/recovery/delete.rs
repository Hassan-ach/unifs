use std::sync::Arc;

use provider_api::CancelFlag;
use storage::{NoProgress, OperationId, Providers};
use types::VaultOp;

use crate::commit::commit_ops;
use crate::error::AppError;
use crate::state::CoreState;
use crate::storage_adapters::{CancelRetry, CapturedCommit, DbStoragePorts};

pub(super) async fn resume_delete(
    state: &mut CoreState,
    operation_id: OperationId,
) -> Result<(), AppError> {
    let provider_list: Vec<(types::AccountId, Arc<dyn provider_api::StorageProvider>)> = state
        .accounts
        .iter()
        .filter_map(|(account_id, runtime)| {
            runtime.provider.as_ref().map(|provider| (*account_id, Arc::clone(provider)))
        })
        .collect();
    let provider_refs: Vec<(types::AccountId, &dyn provider_api::StorageProvider)> =
        provider_list.iter().map(|(id, provider)| (*id, provider.as_ref())).collect();
    let providers = Providers::new(provider_refs);
    let commit = CapturedCommit::default();
    let retry = CancelRetry { cancel: CancelFlag::new() };
    let outcome = {
        let db_holder = std::sync::Mutex::new(&mut state.db);
        let storage = DbStoragePorts::new(&db_holder, Arc::clone(&state.clock));
        let ports = storage::DeletePorts {
            journal: &storage,
            clock: state.clock.as_ref(),
            rng: &mut state.rng,
            commit: &commit,
            progress: &NoProgress,
            retry: &retry,
        };
        storage::resume_delete(
            operation_id,
            support::RetryPolicy::from(&state.config),
            ports,
            &providers,
        )
        .await
    };
    let mut outcome = outcome?;
    if state.db.node(outcome.file_id)?.is_some() {
        commit_ops(state, vec![VaultOp::NodeDeleted { node_id: outcome.file_id }]).await?;
        crate::commit::after_commit(state).await;
    }
    let at = state.clock.now()?;
    {
        let db_holder = std::sync::Mutex::new(&mut state.db);
        let storage = DbStoragePorts::new(&db_holder, Arc::clone(&state.clock));
        storage::finish_delete(&mut outcome.journal, &storage, at)?;
    }
    Ok(())
}
