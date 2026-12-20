use std::sync::Arc;

use tokio::sync::Mutex;

use crate::state::CoreState;

pub(crate) async fn prune(state: &Arc<Mutex<CoreState>>) {
    let result = {
        let guard = state.lock().await;
        guard.db.prune_journal(db::JOURNAL_RETAINED_ROWS)
    };
    match result {
        Ok(0) => {}
        Ok(deleted) => tracing::debug!(deleted, "journal pruned"),
        Err(error) => tracing::warn!(code = %error.code(), "journal prune failed"),
    }
}

async fn backup_pass(state: &Arc<Mutex<CoreState>>) {
    let plan = {
        let mut guard = state.lock().await;
        crate::backup::prepare(&mut guard).await
    };
    match plan {
        Ok(Some(plan)) => {
            let result = crate::backup::run(&plan).await;
            let mut guard = state.lock().await;
            crate::backup::finish(&mut guard, &result);
            if let Err(error) = result {
                tracing::debug!(code = %error.code(), "backup mirror failed");
            }
        }
        Ok(None) => {}
        Err(error) => {
            let mut guard = state.lock().await;
            guard.backup_behind = true;
            tracing::debug!(code = %error.code(), "backup mirror preparation failed");
        }
    }
}

async fn compaction_pass(state: &Arc<Mutex<CoreState>>) {
    let context = {
        let mut guard = state.lock().await;
        crate::compaction::prepare(&mut guard).await
    };
    match context {
        Ok(Some(context)) => {
            let result = crate::compaction::run(&context).await;
            let mut guard = state.lock().await;
            if result.is_ok() {
                crate::compaction::finish(&mut guard, &context);
            }
            if let Err(error) = result {
                tracing::warn!(code = %error.code(), kind = ?error.kind(), "compaction failed");
            }
        }
        Ok(None) => {}
        Err(error) => {
            tracing::warn!(code = %error.code(), kind = ?error.kind(), "compaction preparation failed");
        }
    }
}

pub(crate) async fn run_deletes(state: &Arc<Mutex<CoreState>>) {
    let pending = {
        let guard = state.lock().await;
        crate::recovery::pending_deletes(&guard)
    };
    let pending = match pending {
        Ok(pending) => pending,
        Err(error) => {
            tracing::warn!(code = %error.code(), kind = ?error.kind(), "delete retry preparation failed");
            return;
        }
    };
    for mut retry in pending {
        let result = crate::recovery::run_delete(&mut retry).await;
        let mut guard = state.lock().await;
        match result {
            Ok(outcome) => {
                if let Err(error) = crate::recovery::finish_delete(&mut guard, outcome).await {
                    tracing::warn!(code = %error.code(), kind = ?error.kind(), "delete retry could not finish");
                }
            }
            Err(error) => {
                tracing::debug!(code = %error.code(), kind = ?error.kind(), "delete retry failed");
            }
        }
    }
}

pub(crate) async fn run_backup(state: &Arc<Mutex<CoreState>>) {
    loop {
        let backup_due = {
            let mut guard = state.lock().await;
            std::mem::take(&mut guard.backup_due)
        };
        if !backup_due {
            break;
        }
        backup_pass(state).await;
    }
}

pub(crate) async fn run(state: &Arc<Mutex<CoreState>>) {
    prune(state).await;
    loop {
        let (backup_due, compaction_due) = {
            let mut guard = state.lock().await;
            (std::mem::take(&mut guard.backup_due), std::mem::take(&mut guard.compaction_due))
        };
        if !backup_due && !compaction_due {
            break;
        }
        if backup_due {
            backup_pass(state).await;
        }
        if compaction_due {
            compaction_pass(state).await;
        }
    }
}
