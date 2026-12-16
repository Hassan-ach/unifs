use std::net::SocketAddr;
use std::path::PathBuf;

use ipc::Client;
use protocol::CoreHandle;
use thiserror::Error;

/// The endpoint at which the daemon can be reached.
///
/// The UI layer only holds an `Endpoint` and asks the transport to connect.
/// Swapping the underlying transport (Unix domain socket vs TCP WebSocket)
/// requires no change to any UI code.
#[derive(Clone, Debug)]
pub enum Endpoint {
    /// Connect over a Unix domain socket at the given path.
    Unix(PathBuf),
    /// Connect over a TCP WebSocket listener at the given address.
    WebSocket(SocketAddr),
}

#[derive(Debug, Error)]
pub enum ConnectError {
    #[error("ipc error: {0}")]
    Ipcd(#[from] ipc::IpcdError),
}

pub async fn connect(endpoint: &Endpoint, token: Option<&str>) -> Result<CoreHandle, ConnectError> {
    match endpoint {
        Endpoint::Unix(path) => {
            let handle = Client::connect(path, token).await?;
            Ok(handle.into_handle())
        }
        Endpoint::WebSocket(addr) => {
            let handle = Client::connect_tcp(*addr, token).await?;
            Ok(handle.into_handle())
        }
    }
}
