use nsh_core::prelude::*;

use protocol::{GlobalEvent, SessionStateReport};

use crate::services::daemon::DaemonClient;

use super::connection::ConnectionStatus;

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
}
