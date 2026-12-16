use std::path::PathBuf;
use std::sync::Mutex;

use ipc::IpcdError;
use protocol::{CoreHandle, GlobalEvent, ProtocolError, Query, QueryHandle};
use tracing::{debug, error, info, warn};

#[cfg(not(target_arch = "wasm32"))]
use ipc::Client;

#[cfg(target_arch = "wasm32")]
use ipc::BrowserClient;

pub struct DaemonClient {
    inner: Mutex<DaemonClientInner>,
}

impl Clone for DaemonClient {
    fn clone(&self) -> Self {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Self {
            inner: Mutex::new(DaemonClientInner {
                handle: inner.handle.clone(),
                connect_info: inner.connect_info.clone(),
                token: inner.token.clone(),
                connection_error: inner.connection_error.clone(),
            }),
        }
    }
}

struct DaemonClientInner {
    handle: Option<CoreHandle>,
    connect_info: DaemonConnectInfo,
    token: Option<String>,
    #[allow(dead_code, reason = "reported by connection_error")]
    connection_error: Option<String>,
}

#[cfg(not(target_arch = "wasm32"))]
type DaemonConnectInfo = PathBuf;

#[cfg(target_arch = "wasm32")]
type DaemonConnectInfo = String;

impl DaemonClient {
    pub fn new(connect_info: DaemonConnectInfo, token: Option<&str>) -> Self {
        Self {
            inner: Mutex::new(DaemonClientInner {
                handle: None,
                connect_info,
                token: token.map(|t| t.to_owned()),
                connection_error: None,
            }),
        }
    }

    pub async fn connect(&self) -> Result<(), DaemonError> {
        let (connect_info, token) = {
            let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.handle.is_some() {
                debug!("already connected to the daemon");
                return Ok(());
            }
            (inner.connect_info.clone(), inner.token.clone())
        };

        let env_token = std::env::var("UNIFS_DAEMON_TOKEN").ok();
        let token_ref = token.as_deref().or(env_token.as_deref());

        #[cfg(not(target_arch = "wasm32"))]
        let endpoint = connect_info.display().to_string();
        #[cfg(target_arch = "wasm32")]
        let endpoint = connect_info.clone();
        debug!(%endpoint, "opening the daemon connection");

        #[cfg(not(target_arch = "wasm32"))]
        let connected =
            Client::connect(&connect_info, token_ref).await.map(|client| client.into_handle());

        #[cfg(target_arch = "wasm32")]
        let connected = BrowserClient::connect(&connect_info, token_ref)
            .await
            .map(|client| client.into_handle());

        match connected {
            Ok(handle) => {
                let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                inner.handle = Some(handle);
                inner.connection_error = None;
                info!("connected to the daemon");
                Ok(())
            }
            Err(e) => {
                let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                inner.connection_error = Some(e.to_string());
                error!(%endpoint, error = %e, "cannot connect to the daemon");
                Err(e.into())
            }
        }
    }

    #[allow(dead_code, reason = "part of the client's connection lifecycle")]
    pub fn disconnect(&self) {
        info!("disconnecting from the daemon");
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.handle = None;
        inner.connection_error = None;
    }

    #[allow(dead_code, reason = "part of the client's connection lifecycle")]
    pub fn is_connected(&self) -> bool {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).handle.is_some()
    }

    #[allow(dead_code, reason = "part of the client's connection lifecycle")]
    pub fn connection_error(&self) -> Option<String> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).connection_error.clone()
    }

    #[allow(dead_code, reason = "the UI sends commands through it once it has workflows")]
    pub fn submit(
        &self,
        envelope: protocol::CommandEnvelope,
    ) -> Result<protocol::CommandHandle, DaemonError> {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let handle = inner.handle.as_ref().ok_or_else(|| {
            warn!("cannot submit a command: not connected to the daemon");
            DaemonError::NotConnected
        })?;
        debug!("submitting a command to the daemon");
        handle.submit(envelope).map_err(|e| {
            error!(error = %e, "the daemon refused the command");
            DaemonError::Protocol(e)
        })
    }

    pub fn query(&self, query: Query) -> Result<QueryHandle, DaemonError> {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let handle = inner.handle.as_ref().ok_or_else(|| {
            warn!("cannot query: not connected to the daemon");
            DaemonError::NotConnected
        })?;
        debug!("sending a query to the daemon");
        handle.query(query).map_err(|e| {
            error!(error = %e, "the daemon refused the query");
            DaemonError::Protocol(e)
        })
    }

    pub fn try_next_event(&self) -> Result<Option<GlobalEvent>, DaemonError> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let handle = inner.handle.as_mut().ok_or_else(|| {
            debug!("no daemon events: not connected");
            DaemonError::NotConnected
        })?;
        match handle.try_next_event() {
            Ok(event) => {
                if event.is_some() {
                    debug!("received a daemon event");
                }
                Ok(event)
            }
            Err(e) => {
                error!(error = %e, "reading daemon events failed");
                Err(DaemonError::Protocol(e))
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Default for DaemonClient {
    fn default() -> Self {
        Self::new(ipc::default_socket_path(), None)
    }
}

#[cfg(target_arch = "wasm32")]
impl Default for DaemonClient {
    fn default() -> Self {
        Self::new("ws://localhost/ipc".to_owned(), None)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DaemonError {
    #[error("not connected to daemon")]
    NotConnected,

    #[error("protocol error: {0}")]
    Protocol(#[from] ProtocolError),

    #[error("ipc error: {0}")]
    Ipcd(#[from] IpcdError),
}
