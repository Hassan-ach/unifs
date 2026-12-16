use nsh_core::prelude::*;
use tracing::{info, warn};

use protocol::{GlobalEvent, OperationKind, Progress, SessionStateReport};

use crate::services::connect_message;
use crate::services::daemon::{DaemonClient, DaemonError};

const EVENT_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(200);
const MAX_EVENTS: usize = 50;

#[derive(Clone)]
pub struct AppState {
    daemon_client: DaemonClient,
    connection_status: Signal<ConnectionStatus>,
    error: Signal<Option<String>>,
    events: Signal<Vec<GlobalEvent>>,
    session_epoch: Signal<u32>,
    operations_epoch: Signal<u32>,
    listing_epoch: Signal<u32>,
    status_line: Signal<Option<String>>,
    session_report: Signal<Option<SessionStateReport>>,
    session_error: Signal<Option<String>>,
    session_loading: Signal<bool>,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    pub fn new() -> Self {
        Self {
            daemon_client: DaemonClient::default(),
            connection_status: signal(ConnectionStatus::Connecting),
            error: signal(None),
            events: signal(Vec::new()),
            session_epoch: signal(0),
            operations_epoch: signal(0),
            listing_epoch: signal(0),
            status_line: signal(None),
            session_report: signal(None),
            session_error: signal(None),
            session_loading: signal(false),
        }
    }

    pub fn daemon_client(&self) -> DaemonClient {
        self.daemon_client.clone()
    }

    pub fn connection_status(&self) -> Signal<ConnectionStatus> {
        self.connection_status
    }

    pub fn error(&self) -> Signal<Option<String>> {
        self.error
    }

    pub fn session_epoch(&self) -> Signal<u32> {
        self.session_epoch
    }

    pub fn operations_epoch(&self) -> Signal<u32> {
        self.operations_epoch
    }

    pub fn listing_epoch(&self) -> Signal<u32> {
        self.listing_epoch
    }

    pub fn status_line(&self) -> Signal<Option<String>> {
        self.status_line
    }

    pub fn events(&self) -> Signal<Vec<GlobalEvent>> {
        self.events
    }

    pub fn session_report(&self) -> Signal<Option<SessionStateReport>> {
        self.session_report
    }

    pub fn session_error(&self) -> Signal<Option<String>> {
        self.session_error
    }

    pub fn session_loading(&self) -> Signal<bool> {
        self.session_loading
    }

    pub fn clear_session(&self) {
        self.session_report.set(None);
        self.session_error.set(None);
        self.session_loading.set(false);
    }

    pub fn refresh_session(&self) {
        if !self.connection_status.get().is_connected() {
            self.clear_session();
            return;
        }
        let client = self.daemon_client();
        let state = self.clone();
        self.session_loading.set(true);
        self.session_error.set(None);
        spawn(async move {
            match crate::services::protocol_ui::fetch_session_report(&client).await {
                Ok(report) => {
                    state.session_report.set(Some(report));
                    state.session_error.set(None);
                }
                Err(message) => {
                    state.session_report.set(None);
                    state.session_error.set(Some(message));
                }
            }
            state.session_loading.set(false);
        });
    }

    pub fn bump_session(&self) {
        self.session_epoch.update(|epoch| *epoch += 1);
    }

    pub fn bump_operations(&self) {
        self.operations_epoch.update(|epoch| *epoch += 1);
    }

    pub fn bump_listing(&self) {
        self.listing_epoch.update(|epoch| *epoch += 1);
    }

    pub fn clear_error(&self) {
        self.error.set(None);
    }

    pub fn connect(&self) {
        let client = self.daemon_client();
        let state = self.clone();
        spawn(async move {
            state.set_connecting();
            match client.connect().await {
                Ok(()) => state.set_connected(),
                Err(e) => {
                    state.set_failed(crate::services::connect_message::for_daemon_connect(&e))
                }
            }
        });
    }

    pub fn reconnect(&self) {
        let client = self.daemon_client();
        let state = self.clone();
        spawn(async move {
            state.set_connecting();
            match client.reconnect().await {
                Ok(()) => state.set_connected(),
                Err(e) => {
                    state.set_failed(crate::services::connect_message::for_daemon_connect(&e))
                }
            }
        });
    }

    pub fn poll_events(&self) {
        let client = self.daemon_client();
        let events = self.events;
        let status_line = self.status_line;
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
                        if state.connection_status.get().is_connected() {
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

    pub fn set_connecting(&self) {
        info!("connecting to the daemon");
        self.connection_status.set(ConnectionStatus::Connecting);
        self.error.set(None);
    }

    pub fn set_connected(&self) {
        info!("connected to the daemon");
        self.connection_status.set(ConnectionStatus::Connected);
        self.error.set(None);
    }

    pub fn set_failed(&self, message: impl Into<String>) {
        let message = message.into();
        warn!(error = %message, "the daemon connection failed");
        self.connection_status.set(ConnectionStatus::Failed(message.clone()));
        self.error.set(Some(message));
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ConnectionStatus {
    Disconnected,
    Connecting,
    Connected,
    Failed(String),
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

impl ConnectionStatus {
    pub fn label(&self) -> &'static str {
        match self {
            ConnectionStatus::Disconnected => "Disconnected",
            ConnectionStatus::Connecting => "Connecting\u{2026}",
            ConnectionStatus::Connected => "Connected",
            ConnectionStatus::Failed(_) => "Connection failed",
        }
    }

    pub fn is_connected(&self) -> bool {
        matches!(self, ConnectionStatus::Connected)
    }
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
