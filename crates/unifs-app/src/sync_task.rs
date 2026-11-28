use std::sync::Arc;
use std::time::Duration;

use tokio::runtime::Handle;
use tokio::sync::{watch, Mutex};

use crate::state::CoreState;

pub(crate) async fn run(
    state: Arc<Mutex<CoreState>>,
    runtime: Handle,
    mut shutdown: watch::Receiver<bool>,
) {
    loop {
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
        drop(tokio::task::spawn_blocking(move || {
            runtime.block_on(async move {
                let mut guard = state.lock().await;
                if guard.session.is_some() {
                    if let Err(error) = crate::sync_flow::poll_once(&mut guard).await {
                        tracing::warn!(code = %error.code(), kind = ?error.kind(), "poll failed");
                    }
                }
            });
        }));
    }
}
