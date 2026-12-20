use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use async_broadcast::{broadcast, Sender as GlobalEventSender};
use async_channel::{bounded, Receiver};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use protocol::{
    CommandRequest, CoreHandle, CoreToUi, QueryEnvelope, QueryReply, QueryReplySender,
    RequestEventSender, UiToCore, WireEnvelope,
};
use std::net::SocketAddr;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpStream, UnixStream};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::{client_async_with_config, tungstenite::Message, WebSocketStream};
use types::RequestId;

use crate::connection::websocket_config;
use crate::error::IpcdError;
use crate::framing::{deserialize_core_to_ui, serialize};

const COMMAND_CAPACITY: usize = 64;
const QUERY_CAPACITY: usize = 64;
const EVENT_CAPACITY: usize = 256;
const WS_URL: &str = "ws://localhost/ipc";

type WsSink<S> = SplitSink<WebSocketStream<S>, Message>;
type WsReceiver<S> = SplitStream<WebSocketStream<S>>;

struct Pending {
    queries: HashMap<u64, QueryReplySender>,
    commands: HashMap<RequestId, RequestEventSender>,
}

impl Pending {
    fn new() -> Self {
        Self { queries: HashMap::new(), commands: HashMap::new() }
    }
}

pub struct Client {
    handle: CoreHandle,
    task: JoinHandle<()>,
}

pub async fn open_websocket(
    socket: impl AsRef<Path>,
) -> Result<WebSocketStream<UnixStream>, IpcdError> {
    let stream = UnixStream::connect(socket.as_ref()).await?;
    let request = WS_URL.into_client_request()?;
    let (ws, _) = client_async_with_config(request, stream, Some(websocket_config())).await?;
    Ok(ws)
}

impl Client {
    pub async fn connect(socket: impl AsRef<Path>) -> Result<Self, IpcdError> {
        let ws = open_websocket(socket).await?;
        Self::post_connect(ws).await
    }

    /// Connect to the daemon over a TCP WebSocket listener (e.g. `127.0.0.1:PORT`).
    /// Used when the daemon is reached via a network socket rather than a Unix domain socket.
    pub async fn connect_tcp(addr: SocketAddr) -> Result<Self, IpcdError> {
        let stream = TcpStream::connect(addr).await?;
        let request = format!("ws://{}", addr).into_client_request()?;
        let (ws, _) = client_async_with_config(request, stream, Some(websocket_config())).await?;
        Self::post_connect(ws).await
    }

    pub fn handle(&self) -> &CoreHandle {
        &self.handle
    }

    pub fn into_handle(self) -> CoreHandle {
        self.handle
    }

    pub async fn close(self) {
        let Self { handle, task } = self;
        drop(handle);
        if let Err(error) = task.await {
            tracing::warn!(%error, "ipc bridge task ended without a clean shutdown");
        }
    }

    async fn post_connect<S>(ws: WebSocketStream<S>) -> Result<Self, IpcdError>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let (ws_tx, ws_rx) = ws.split();
        let (handle, task) = start_bridge(ws_tx, ws_rx);
        Ok(Self { handle, task })
    }
}

fn start_bridge<S>(ws_tx: WsSink<S>, ws_rx: WsReceiver<S>) -> (CoreHandle, JoinHandle<()>)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (command_tx, command_rx) = bounded(COMMAND_CAPACITY);
    let (query_tx, query_rx) = bounded(QUERY_CAPACITY);
    let (mut global_tx, global_rx) = broadcast(EVENT_CAPACITY);
    global_tx.set_overflow(true);
    let handle = CoreHandle::new(command_tx, query_tx, global_rx);
    let task = tokio::spawn(run_bridge(ws_tx, ws_rx, command_rx, query_rx, global_tx));
    (handle, task)
}

async fn run_bridge<S>(
    mut ws_tx: WsSink<S>,
    mut ws_rx: WsReceiver<S>,
    command_rx: Receiver<CommandRequest>,
    query_rx: Receiver<QueryEnvelope>,
    global_tx: GlobalEventSender<protocol::GlobalEvent>,
) where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let pending = Arc::new(Mutex::new(Pending::new()));
    let next_correlation = AtomicU64::new(1);
    let mut commands_open = true;
    let mut queries_open = true;

    loop {
        if !commands_open && !queries_open {
            break;
        }
        tokio::select! {
            command = command_rx.recv(), if commands_open => {
                match command {
                    Ok(request) => {
                        if handle_outbound_command(
                            &mut ws_tx,
                            &pending,
                            &next_correlation,
                            request,
                        )
                        .await
                        .is_err()
                        {
                            break;
                        }
                    }
                    Err(_) => commands_open = false,
                }
            }
            query = query_rx.recv(), if queries_open => {
                match query {
                    Ok(envelope) => {
                        if handle_outbound_query(
                            &mut ws_tx,
                            &pending,
                            &next_correlation,
                            envelope,
                        )
                        .await
                        .is_err()
                        {
                            break;
                        }
                    }
                    Err(_) => queries_open = false,
                }
            }
            inbound = ws_rx.next() => {
                match inbound {
                    Some(Ok(Message::Text(text))) => {
                        if handle_inbound(&pending, &global_tx, &text).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(_)) => break,
                    _ => {}
                }
            }
        }
    }

    let _ = ws_tx.close().await;
    drop(global_tx);
}

async fn handle_outbound_command<S>(
    ws_tx: &mut WsSink<S>,
    pending: &Arc<Mutex<Pending>>,
    next_correlation: &AtomicU64,
    request: CommandRequest,
) -> Result<(), IpcdError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (envelope, events) = request.into_parts();
    let request_id = envelope.request_id();
    pending.lock().await.commands.insert(request_id, events);
    let correlation = next_correlation.fetch_add(1, Ordering::Relaxed);
    let outbound = serialize(&WireEnvelope::new(UiToCore::Submit { correlation, envelope }))?;
    ws_tx.send(Message::Text(outbound)).await?;
    Ok(())
}

async fn handle_outbound_query<S>(
    ws_tx: &mut WsSink<S>,
    pending: &Arc<Mutex<Pending>>,
    next_correlation: &AtomicU64,
    envelope: QueryEnvelope,
) -> Result<(), IpcdError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (query, reply) = envelope.into_parts();
    let correlation = next_correlation.fetch_add(1, Ordering::Relaxed);
    pending.lock().await.queries.insert(correlation, reply);
    let outbound = serialize(&WireEnvelope::new(UiToCore::Query { correlation, query }))?;
    ws_tx.send(Message::Text(outbound)).await?;
    Ok(())
}

async fn handle_inbound(
    pending: &Arc<Mutex<Pending>>,
    global_tx: &GlobalEventSender<protocol::GlobalEvent>,
    text: &str,
) -> Result<(), IpcdError> {
    let envelope = deserialize_core_to_ui(text)?;
    match envelope.body {
        CoreToUi::Pong => {}
        CoreToUi::OpenUrl { .. } => {}
        CoreToUi::GlobalEvent(event) => {
            let _ = global_tx.try_broadcast(event);
        }
        CoreToUi::QueryReply { correlation, reply } => {
            let mut map = pending.lock().await;
            if let Some(sender) = map.queries.remove(&correlation) {
                deliver_query_reply(sender, reply);
            }
        }
        CoreToUi::RequestEvent { request_id, event } => {
            let terminal = event.is_terminal();
            let mut map = pending.lock().await;
            if let Some(events) = map.commands.get(&request_id) {
                let _ = events.send(event);
                if terminal {
                    map.commands.remove(&request_id);
                }
            }
        }
        CoreToUi::Error { .. } => {}
    }
    Ok(())
}

fn deliver_query_reply(sender: QueryReplySender, reply: QueryReply) {
    match reply {
        QueryReply::Ok(result) => {
            let _ = sender.reply(result);
        }
        QueryReply::Failed(error) => {
            let _ = sender.fail(error);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::io::duplex;
    use tokio::runtime::{Builder, Runtime};
    use tokio_tungstenite::tungstenite::protocol::Role;
    use tokio_tungstenite::WebSocketStream;

    use super::*;

    const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
    const DUPLEX_CAPACITY: usize = 4096;

    fn test_runtime() -> Runtime {
        Builder::new_current_thread().enable_all().build().expect("tokio runtime")
    }

    #[test]
    fn close_sends_a_websocket_close_frame_before_the_client_runtime_exits() {
        let (client_io, server_io) = duplex(DUPLEX_CAPACITY);

        let client_runtime = test_runtime();
        client_runtime.block_on(async {
            let client_ws = WebSocketStream::from_raw_socket(client_io, Role::Client, None).await;
            let client = Client::post_connect(client_ws).await.expect("client bridge");
            client.close().await;
        });
        drop(client_runtime);

        let observer_runtime = test_runtime();
        let received = observer_runtime.block_on(async {
            let mut observer =
                WebSocketStream::from_raw_socket(server_io, Role::Server, None).await;
            tokio::time::timeout(CLOSE_TIMEOUT, observer.next())
                .await
                .expect("close frame received before the timeout")
        });

        assert!(
            matches!(received, Some(Ok(Message::Close(_)))),
            "expected a close frame, got {received:?}"
        );
    }
}
