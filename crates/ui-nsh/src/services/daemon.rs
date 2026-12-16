use std::cell::RefCell;
use std::rc::Rc;

use ipc::IpcdError;
use protocol::{
    Command, CommandEnvelope, CommandHandle, CoreHandle, GlobalEvent, ProtocolError, Query,
    QueryHandle,
};
use tracing::{debug, error, info, warn};
use types::RequestId;
use uuid::Uuid;

use crate::services::transport::{connect, Endpoint};

#[cfg(target_arch = "wasm32")]
use ipc::BrowserClient;

#[derive(Clone)]
pub struct DaemonClient {
    endpoint: Rc<RefCell<Endpoint>>,
    handle: Rc<RefCell<Option<CoreHandle>>>,
}

impl DaemonClient {
    fn new(endpoint: Endpoint) -> Self {
        Self { endpoint: Rc::new(RefCell::new(endpoint)), handle: Rc::new(RefCell::new(None)) }
    }

    /// Override the endpoint before connecting. Useful when the user provides
    /// a custom socket path or WebSocket address.
    pub fn set_endpoint(&self, endpoint: Endpoint) {
        *self.endpoint.borrow_mut() = endpoint;
    }

    fn endpoint_label(&self) -> String {
        match &*self.endpoint.borrow() {
            Endpoint::Unix(path) => path.display().to_string(),
            Endpoint::WebSocket(addr) => addr.to_string(),
        }
    }

    async fn open(endpoint: &Endpoint, token: Option<&str>) -> Result<CoreHandle, DaemonError> {
        connect(endpoint, token).await.map_err(DaemonError::Transport)
    }

    /// Connect using the `UNIFS_DAEMON_TOKEN` environment variable.
    pub async fn connect(&self) -> Result<(), DaemonError> {
        self.connect_with_token(std::env::var("UNIFS_DAEMON_TOKEN").ok().as_deref()).await
    }

    /// Connect with an explicit token, overriding the environment variable.
    pub async fn connect_with_token(&self, token: Option<&str>) -> Result<(), DaemonError> {
        if self.handle.borrow().is_some() {
            debug!("already connected to the daemon");
            return Ok(());
        }
        let endpoint = self.endpoint_label();
        debug!(%endpoint, "opening the daemon connection");
        let endpoint_value = self.endpoint.borrow().clone();
        match Self::open(&endpoint_value, token).await {
            Ok(handle) => {
                *self.handle.borrow_mut() = Some(handle);
                info!("connected to the daemon");
                Ok(())
            }
            Err(e) => {
                error!(%endpoint, error = %e, "cannot connect to the daemon");
                Err(e)
            }
        }
    }

    pub fn query(&self, query: Query) -> Result<QueryHandle, DaemonError> {
        let handle = self.handle.borrow();
        let handle = handle.as_ref().ok_or_else(|| {
            warn!("cannot query: not connected to the daemon");
            DaemonError::NotConnected
        })?;
        debug!("sending a query to the daemon");
        handle.query(query).map_err(|e| {
            error!(error = %e, "the daemon refused the query");
            DaemonError::Protocol(e)
        })
    }

    /// Submit a command to the daemon and return a handle for collecting terminal events.
    pub fn submit_command(&self, command: Command) -> Result<CommandHandle, DaemonError> {
        let handle = self.handle.borrow();
        let handle = handle.as_ref().ok_or_else(|| {
            warn!("cannot submit command: not connected to the daemon");
            DaemonError::NotConnected
        })?;
        debug!("submitting a command to the daemon");
        let request_id = RequestId::from_uuid(Uuid::new_v4());
        let envelope = CommandEnvelope::new(request_id, command);
        handle.submit(envelope).map_err(|e| {
            error!(error = %e, "the daemon refused the command");
            DaemonError::Protocol(e)
        })
    }

    pub fn try_next_event(&self) -> Result<Option<GlobalEvent>, DaemonError> {
        let mut handle = self.handle.borrow_mut();
        let handle = handle.as_mut().ok_or_else(|| {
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
        Self::new(Endpoint::Unix(ipc::default_socket_path()))
    }
}

#[cfg(target_arch = "wasm32")]
impl Default for DaemonClient {
    fn default() -> Self {
        Self::new(Endpoint::WebSocket(std::net::SocketAddr::from(([127, 0, 0, 1], 8080))))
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

    #[error("transport error: {0}")]
    Transport(#[from] crate::services::transport::ConnectError),
}
