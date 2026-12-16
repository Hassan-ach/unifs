use nsh_core::prelude::*;

use protocol::{GlobalEvent, OperationKind, Progress};

use crate::services::connect_message;
use crate::services::daemon::DaemonError;

use super::AppState;

const EVENT_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(200);
const MAX_EVENTS: usize = 50;

impl AppState {
    pub fn poll_events(&self) {
        let client = self.daemon_client();
        let events = self.events();
        let status_line = self.status_line();
        let state = self.clone();
        set_interval(EVENT_POLL_INTERVAL, move || {
            let mut refresh_session = false;
            let mut refresh_operations = false;
            let mut refresh_listing = false;
            for _ in 0..MAX_EVENTS {
                match client.try_next_event() {
                    Ok(Some(event)) => {
                        status_line
                            .set(Some(crate::services::protocol_ui::global_event_summary(&event)));
                        refresh_session |= matches!(
                            event,
                            GlobalEvent::VaultUnlocked(_)
                                | GlobalEvent::VaultLocked
                                | GlobalEvent::AccountStatusChanged(_)
                                | GlobalEvent::RecoveryStatusChanged(_)
                        );
                        refresh_operations |= matches!(event, GlobalEvent::OperationProgress(_));
                        refresh_listing |= listing_should_reload(&event);
                        events.update(|list| {
                            list.push(event);
                            if list.len() > MAX_EVENTS {
                                list.remove(0);
                            }
                        });
                    }
                    Ok(None) => break,
                    Err(DaemonError::NotConnected) => break,
                    Err(error) => {
                        if state.connection_status().get().is_connected() {
                            state.set_failed(connect_message::for_daemon_connect(&error));
                        }
                        break;
                    }
                }
            }
            if refresh_session {
                state.bump_session();
            }
            if refresh_operations {
                state.bump_operations();
            }
            if refresh_listing {
                state.bump_listing();
            }
        });
    }
}

fn listing_should_reload(event: &GlobalEvent) -> bool {
    match event {
        GlobalEvent::FileFlagged(_) | GlobalEvent::SyncStateChanged(_) => true,
        GlobalEvent::OperationProgress(progress) => {
            matches!(
                progress.kind,
                OperationKind::UploadFiles
                    | OperationKind::CreateFolder
                    | OperationKind::Rename
                    | OperationKind::Move
                    | OperationKind::Delete
            ) && progress_is_complete(&progress.progress)
        }
        _ => false,
    }
}

fn progress_is_complete(progress: &Progress) -> bool {
    progress.total.is_some_and(|total| progress.completed >= total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{OperationProgress, ProgressUnit, SyncState, SyncStateChanged};
    use types::RequestId;
    use uuid::Uuid;

    fn folder_progress(completed: u64, total: Option<u64>) -> GlobalEvent {
        GlobalEvent::OperationProgress(OperationProgress {
            request_id: RequestId::from_uuid(Uuid::nil()),
            kind: OperationKind::CreateFolder,
            progress: Progress { completed, total, unit: ProgressUnit::Steps },
        })
    }

    #[test]
    fn listing_reloads_when_a_file_mutation_finishes() {
        assert!(listing_should_reload(&folder_progress(1, Some(1))));
    }

    #[test]
    fn listing_ignores_in_flight_file_mutations() {
        assert!(!listing_should_reload(&folder_progress(0, Some(1))));
        assert!(!listing_should_reload(&GlobalEvent::VaultLocked));
    }

    #[test]
    fn listing_reloads_when_sync_state_changes() {
        assert!(listing_should_reload(&GlobalEvent::SyncStateChanged(SyncStateChanged {
            state: SyncState::Idle,
            last_synced_revision: None,
            pending_local_changes: 0,
        })));
    }
}
