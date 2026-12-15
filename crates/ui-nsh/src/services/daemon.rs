use std::path::PathBuf;
use std::sync::Mutex;

use ipc::{Client, IpcdError};
use protocol::{CoreHandle, GlobalEvent, ProtocolError, Query, QueryHandle};

pub struct DaemonClient {
    inner: Mutex<DaemonClientInner>,
}

impl Clone for DaemonClient {
    fn clone(&self) -> Self {
        Self {
            inner: Mutex::new(DaemonClientInner {
                handle: self.inner.lock().unwrap_or_else(|e| e.into_inner()).handle.clone(),
                socket_path: self.inner.lock().unwrap_or_else(|e| e.into_inner()).socket_path.clone(),
                token: self.inner.lock().unwrap_or_else(|e| e.into_inner()).token.clone(),
                connection_error: self.inner.lock().unwrap_or_else(|e| e.into_inner()).connection_error.clone(),
            }),
        }
    }
}

struct DaemonClientInner {
    handle: Option<CoreHandle>,
    socket_path: PathBuf,
    token: Option<String>,
    connection_error: Option<String>,
}

impl DaemonClient {
    pub fn new(socket_path: impl Into<PathBuf>, token: Option<&str>) -> Self {
        Self {
            inner: Mutex::new(DaemonClientInner {
                handle: None,
                socket_path: socket_path.into(),
                token: token.map(|t| t.to_owned()),
                connection_error: None,
            }),
        }
    }

    pub async fn connect(&self) -> Result<(), DaemonError> {
        let (socket_path, token) = {
            let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.handle.is_some() {
                return Ok(());
            }
            (inner.socket_path.clone(), inner.token.clone())
        };

        let env_token = std::env::var("UNIFS_DAEMON_TOKEN").ok();
        let token_ref = token.as_deref().or(env_token.as_deref());

        let client = Client::connect(&socket_path, token_ref).await?;
        let handle = client.into_handle();

        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.handle = Some(handle);
        inner.connection_error = None;
        Ok(())
    }

    pub fn disconnect(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.handle = None;
        inner.connection_error = None;
    }

    pub fn is_connected(&self) -> bool {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).handle.is_some()
    }

    pub fn connection_error(&self) -> Option<String> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).connection_error.clone()
    }

    pub fn submit(
        &self,
        envelope: protocol::CommandEnvelope,
    ) -> Result<protocol::CommandHandle, DaemonError> {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let handle = inner.handle.as_ref().ok_or(DaemonError::NotConnected)?;
        handle.submit(envelope).map_err(DaemonError::Protocol)
    }

    pub fn query(&self, query: Query) -> Result<QueryHandle, DaemonError> {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let handle = inner.handle.as_ref().ok_or(DaemonError::NotConnected)?;
        handle.query(query).map_err(DaemonError::Protocol)
    }

    pub fn try_next_event(&self) -> Result<Option<GlobalEvent>, DaemonError> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let handle = inner.handle.as_mut().ok_or(DaemonError::NotConnected)?;
        handle.try_next_event().map_err(DaemonError::Protocol)
    }
}

impl Default for DaemonClient {
    fn default() -> Self {
        Self::new(ipc::default_socket_path(), None)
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
