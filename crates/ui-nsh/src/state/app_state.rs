use nsh_core::prelude::*;
use tracing::{info, warn};

use protocol::GlobalEvent;

use crate::services::daemon::DaemonClient;
use crate::services::transport::Endpoint;

const EVENT_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(200);
const MAX_EVENTS: usize = 50;

#[derive(Clone)]
pub struct AppState {
    daemon_client: DaemonClient,
    connection_status: Signal<ConnectionStatus>,
    error: Signal<Option<String>>,
    events: Signal<Vec<GlobalEvent>>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            daemon_client: DaemonClient::default(),
            connection_status: signal(ConnectionStatus::Disconnected),
            error: signal(None),
            events: signal(Vec::new()),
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

    pub fn events(&self) -> Signal<Vec<GlobalEvent>> {
        self.events
    }

    pub fn connect(&self) {
        let client = self.daemon_client();
        let state = self.clone();
        spawn(async move {
            state.set_connecting();
            match client.connect().await {
                Ok(()) => state.set_connected(),
                Err(e) => state.set_failed(e.to_string()),
            }
        });
    }

    /// Connect using a user-provided endpoint and token.
    pub fn connect_with_credentials(&self, endpoint: Endpoint, token: Option<String>) {
        let client = self.daemon_client();
        client.set_endpoint(endpoint);
        let state = self.clone();
        spawn(async move {
            state.set_connecting();
            match client.connect_with_token(token.as_deref()).await {
                Ok(()) => state.set_connected(),
                Err(e) => state.set_failed(e.to_string()),
            }
        });
    }

    pub fn poll_events(&self) {
        let client = self.daemon_client();
        let events = self.events;
        set_interval(EVENT_POLL_INTERVAL, move || {
            if let Ok(Some(event)) = client.try_next_event() {
                events.update(|list| {
                    list.push(event);
                    if list.len() > MAX_EVENTS {
                        list.remove(0);
                    }
                });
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
        self.connection_status.set(ConnectionStatus::Failed(message));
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
