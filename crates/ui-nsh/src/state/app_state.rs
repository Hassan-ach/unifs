use nsh_core::prelude::*;

use protocol::{AccountSummary, GlobalEvent, SessionStateReport};

use crate::services::daemon::DaemonClient;

#[derive(Clone)]
pub struct AppState {
    daemon_client: DaemonClient,
    connection_status: Signal<ConnectionStatus>,
    session_state: Signal<Option<SessionStateReport>>,
    error: Signal<Option<String>>,
    events: Signal<Vec<GlobalEvent>>,
    accounts: Signal<Vec<AccountSummary>>,
}

impl AppState {
    pub fn new() -> Self {
        let daemon_client = DaemonClient::default();
        Self {
            daemon_client: daemon_client.clone(),
            connection_status: signal(ConnectionStatus::Disconnected),
            session_state: signal(None),
            error: signal(None),
            events: signal(Vec::new()),
            accounts: signal(Vec::new()),
        }
    }

    pub fn daemon_client(&self) -> DaemonClient {
        self.daemon_client.clone()
    }

    pub fn connection_status(&self) -> Signal<ConnectionStatus> {
        self.connection_status
    }

    pub fn session_state(&self) -> Signal<Option<SessionStateReport>> {
        self.session_state
    }

    pub fn error(&self) -> Signal<Option<String>> {
        self.error
    }

    pub fn events(&self) -> Signal<Vec<GlobalEvent>> {
        self.events
    }

    pub fn accounts(&self) -> Signal<Vec<AccountSummary>> {
        self.accounts
    }

    pub fn set_connecting(&self) {
        self.connection_status.set(ConnectionStatus::Connecting);
        self.error.set(None);
    }

    pub fn set_connected(&self) {
        self.connection_status.set(ConnectionStatus::Connected);
        self.error.set(None);
    }

    pub fn set_failed(&self, message: impl Into<String>) {
        self.connection_status.set(ConnectionStatus::Failed(message.into()));
    }

    pub fn set_disconnected(&self) {
        self.connection_status.set(ConnectionStatus::Disconnected);
        self.session_state.set(None);
        self.accounts.set(Vec::new());
    }

    pub fn set_session_state(&self, report: SessionStateReport) {
        self.session_state.set(Some(report));
    }

    pub fn set_error(&self, message: impl Into<String>) {
        self.error.set(Some(message.into()));
    }

    pub fn clear_error(&self) {
        self.error.set(None);
    }

    pub fn push_event(&self, event: GlobalEvent) {
        self.events.update(|list| {
            list.push(event);
            if list.len() > 50 {
                list.remove(0);
            }
        });
    }

    pub fn set_accounts(&self, accounts: Vec<AccountSummary>) {
        self.accounts.set(accounts);
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ConnectionStatus {
    Disconnected,
    Connecting,
    Connected,
    Failed(String),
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
