use std::cell::RefCell;
use std::rc::Rc;

use ipc::IpcdError;
use protocol::{CoreHandle, GlobalEvent, ProtocolError, Query, QueryHandle};
use tracing::{debug, error, info, warn};

use crate::services::transport::{connect, Endpoint};

#[cfg(target_arch = "wasm32")]
use ipc::BrowserClient;

#[derive(Clone)]
pub struct DaemonClient {
    endpoint: Endpoint,
    handle: Rc<RefCell<Option<CoreHandle>>>,
}

impl DaemonClient {
    fn new(endpoint: Endpoint) -> Self {
        Self { endpoint, handle: Rc::new(RefCell::new(None)) }
    }

    fn endpoint_label(&self) -> String {
        match &self.endpoint {
            Endpoint::Unix(path) => path.display().to_string(),
            Endpoint::WebSocket(addr) => addr.to_string(),
        }
    }

    async fn open(endpoint: &Endpoint, token: Option<&str>) -> Result<CoreHandle, DaemonError> {
        connect(endpoint, token).await.map_err(DaemonError::Transport)
    }

    pub async fn connect(&self) -> Result<(), DaemonError> {
        if self.handle.borrow().is_some() {
            debug!("already connected to the daemon");
            return Ok(());
        }
        let endpoint = self.endpoint_label();
        debug!(%endpoint, "opening the daemon connection");
        let token = std::env::var("UNIFS_DAEMON_TOKEN").ok();
        match Self::open(&self.endpoint, token.as_deref()).await {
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
