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
                match crate::sync_flow::poll_once(&mut guard).await {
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
                        let _ = guard.global.try_broadcast(GlobalEvent::SyncStateChanged(
                            SyncStateChanged {
                                state: SyncState::Offline,
                                last_synced_revision: Some(guard.applied.applied_through()),
                                pending_local_changes: guard.operations.running_mutations(),
                            },
                        ));
                        true
                    }
                }
            })
        })
        .await
        {
            offline = next_offline;
        }
    }
}

#[cfg(test)]
mod tests;
