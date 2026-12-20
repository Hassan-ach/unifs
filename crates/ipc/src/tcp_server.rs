use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::Arc;

use protocol::CoreHandle;
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio_tungstenite::accept_hdr_async_with_config;
use tokio_tungstenite::tungstenite::handshake::server::{
    Callback, ErrorResponse, Request, Response,
};
use tokio_tungstenite::tungstenite::http::StatusCode;

use crate::accept::{classify_accept_error, AcceptAction, ACCEPT_BACKOFF};
use crate::connection::{serve_connection, websocket_config, ConnectionGuard};
use crate::error::IpcdError;

pub struct TcpServer {
    handle: CoreHandle,
    listener: TcpListener,
    addr: SocketAddr,
    max_connections: usize,
    allowed_origins: Arc<[String]>,
    active_connections: Arc<Mutex<HashSet<uuid::Uuid>>>,
}

impl TcpServer {
    pub async fn bind(
        handle: CoreHandle,
        addr: SocketAddr,
        max_connections: usize,
        allowed_origins: Vec<String>,
    ) -> Result<Self, IpcdError> {
        let listener = TcpListener::bind(addr).await?;
        Ok(Self {
            handle,
            listener,
            addr,
            max_connections,
            allowed_origins: allowed_origins.into(),
            active_connections: Arc::new(Mutex::new(HashSet::new())),
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub async fn run(self) -> Result<(), IpcdError> {
        tracing::info!(addr = %self.addr, max_connections = self.max_connections, "tcp ws server accepting connections");

        let active_connections = self.active_connections;
        let handle = self.handle;
        let allowed_origins = self.allowed_origins;

        loop {
            let (stream, peer) = match self.listener.accept().await {
                Ok(accepted) => accepted,
                Err(error) => match classify_accept_error(&error) {
                    AcceptAction::Retry => continue,
                    AcceptAction::BackOff => {
                        tracing::warn!(error = %error, "accept failed, backing off before retrying");
                        tokio::time::sleep(ACCEPT_BACKOFF).await;
                        continue;
                    }
                    AcceptAction::Fatal => {
                        tracing::error!(
                            addr = %self.addr,
                            error = %error,
                            "tcp websocket accept failed"
                        );
                        return Err(error.into());
                    }
                },
            };
            let handle = handle.clone();
            let active_connections = Arc::clone(&active_connections);
            let allowed_origins = Arc::clone(&allowed_origins);
            let max_connections = self.max_connections;

            tracing::debug!(peer = %peer, "new tcp connection accepted");

            tokio::spawn(async move {
                let mut active = active_connections.lock().await;
                if active.len() >= max_connections {
                    tracing::warn!(peer = %peer, active = active.len(), max = max_connections, "connection limit reached, rejecting");
                    return;
                }
                let connection_id = uuid::Uuid::new_v4();
                active.insert(connection_id);
                drop(active);

                let _guard = ConnectionGuard { active_connections, connection_id };

                let result: Result<(), IpcdError> = async {
                    let origin_check = OriginCheck { allowed_origins };
                    let ws = accept_hdr_async_with_config(
                        stream,
                        origin_check,
                        Some(websocket_config()),
                    )
                    .await?;
                    serve_connection(ws, handle).await
                }
                .await;

                match result {
                    Ok(()) => tracing::debug!(peer = %peer, "tcp client connection closed"),
                    Err(e) => tracing::warn!(peer = %peer, "tcp client connection error: {e}"),
                }
            });
        }
    }
}

struct OriginCheck {
    allowed_origins: Arc<[String]>,
}

impl Callback for OriginCheck {
    fn on_request(self, request: &Request, response: Response) -> Result<Response, ErrorResponse> {
        let Some(origin) = request.headers().get("origin") else {
            return Ok(response);
        };
        let allowed = origin
            .to_str()
            .is_ok_and(|origin| self.allowed_origins.iter().any(|allowed| allowed == origin));
        if allowed {
            Ok(response)
        } else {
            Err(forbidden_response())
        }
    }
}

fn forbidden_response() -> ErrorResponse {
    let mut response = ErrorResponse::new(None);
    *response.status_mut() = StatusCode::FORBIDDEN;
    response
}
