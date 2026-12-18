use nsh_core::prelude::*;
use tracing::{info, warn};

use super::AppState;

impl AppState {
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

    pub fn set_connecting(&self) {
        info!("connecting to the daemon");
        self.connection_status().set(ConnectionStatus::Connecting);
        self.error().set(None);
    }

    pub fn set_connected(&self) {
        info!("connected to the daemon");
        self.connection_status().set(ConnectionStatus::Connected);
        self.error().set(None);
    }

    pub fn set_failed(&self, message: impl Into<String>) {
        let message = message.into();
        warn!(error = %message, "the daemon connection failed");
        self.connection_status().set(ConnectionStatus::Failed(message.clone()));
        self.error().set(Some(message));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_status_labels_and_is_connected() {
        assert_eq!(ConnectionStatus::Disconnected.label(), "Disconnected");
        assert_eq!(ConnectionStatus::Connecting.label(), "Connecting\u{2026}");
        assert_eq!(ConnectionStatus::Connected.label(), "Connected");
        assert_eq!(ConnectionStatus::Failed("err".to_owned()).label(), "Connection failed");

        assert!(!ConnectionStatus::Disconnected.is_connected());
        assert!(!ConnectionStatus::Connecting.is_connected());
        assert!(ConnectionStatus::Connected.is_connected());
        assert!(!ConnectionStatus::Failed("err".to_owned()).is_connected());
    }
}
