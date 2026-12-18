use std::sync::Arc;
use std::time::Duration;

use protocol::{GlobalEvent, SyncState, SyncStateChanged};
use tokio::runtime::Handle;
use tokio::sync::{watch, Mutex};

use crate::state::CoreState;

pub(crate) async fn run(
    state: Arc<Mutex<CoreState>>,
    runtime: Handle,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut offline = false;
    loop {
        if *shutdown.borrow() {
            break;
        }
        let interval_ms = {
            let guard = state.lock().await;
            guard.config.sync_poll_interval()
        };
        let wait = Duration::from_millis(interval_ms.max(50));
        tokio::select! {
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    break;
                }
            }
            () = tokio::time::sleep(wait) => {}
        }
        if shutdown.has_changed().unwrap_or(false) || *shutdown.borrow() {
            break;
        }
        let state = Arc::clone(&state);
        let runtime = runtime.clone();
        let was_offline = offline;
        if let Ok(next_offline) = tokio::task::spawn_blocking(move || {
            runtime.block_on(async move {
                let mut guard = state.lock().await;
                if guard.session.is_none() {
                    return was_offline;
                }
                let snapshot = match crate::sync_flow::prepare(&mut guard).await {
                    Ok(Some(snapshot)) => snapshot,
                    Ok(None) => return was_offline,
                    Err(error) => {
                        tracing::warn!(code = %error.code(), kind = ?error.kind(), "poll preparation failed");
                        emit_offline(&guard);
                        return true;
                    }
                };
                drop(guard);
                let planned = crate::sync_flow::plan(&snapshot).await;
                let mut guard = state.lock().await;
                let polled = match planned {
                    Ok(work) => crate::sync_flow::apply(&mut guard, snapshot, work).await,
                    Err(error) => Err(error),
                };
                let offline = match polled {
                    Ok(()) => {
                        if was_offline && !guard.sync_paused {
                            let _ = guard.global.try_broadcast(GlobalEvent::SyncStateChanged(
                                SyncStateChanged {
                                    state: SyncState::Idle,
                                    last_synced_revision: Some(guard.applied.applied_through()),
                                    pending_local_changes: guard.operations.running_mutations(),
                                },
                            ));
                        }
                        false
                    }
                    Err(error) => {
                        tracing::warn!(code = %error.code(), kind = ?error.kind(), "poll failed");
                        emit_offline(&guard);
                        true
                    }
                };
                drop(guard);
                crate::maintenance::run_backup(&state).await;
                offline
            })
        })
        .await
        {
            offline = next_offline;
        }
    }
}

fn emit_offline(state: &CoreState) {
    let _ = state.global.try_broadcast(GlobalEvent::SyncStateChanged(SyncStateChanged {
        state: SyncState::Offline,
        last_synced_revision: Some(state.applied.applied_through()),
        pending_local_changes: state.operations.running_mutations(),
    }));
}

#[cfg(test)]
mod tests;
