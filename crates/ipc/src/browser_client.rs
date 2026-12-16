//! Browser WebSocket client for wasm32 targets.
//! Connects to the daemon's TCP/HTTP WebSocket listener using the browser's
//! native WebSocket API.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::sync::Mutex;

use js_sys::JsString;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{MessageEvent, WebSocket};

use async_broadcast::{broadcast, Sender as GlobalEventSender};
use async_channel::{bounded, Receiver, Sender};
use futures_util::future::{select as future_select, Either};

use protocol::{CommandRequest, CoreHandle, QueryEnvelope, UiToCore, WireEnvelope};
use types::RequestId;

use crate::error::IpcdError;
use crate::framing::{deserialize_core_to_ui, serialize};

const COMMAND_CAPACITY: usize = 64;
const QUERY_CAPACITY: usize = 64;
const EVENT_CAPACITY: usize = 256;

pub struct BrowserClient {
    handle: CoreHandle,
}

impl BrowserClient {
    pub async fn connect(url: &str, token: Option<&str>) -> Result<Self, IpcdError> {
        let ws = WebSocket::new(url)
            .map_err(|e| IpcdError::Protocol(format!("failed to create websocket: {e:?}")))?;

        // Wait for the open event before sending anything.
        let (open_tx, open_rx) = bounded::<()>(1);
        let open_tx = Rc::new(RefCell::new(Some(open_tx)));
        let open_tx_clone = open_tx.clone();
        let onopen: Closure<dyn FnMut()> = Closure::wrap(Box::new(move || {
            if let Some(tx) = open_tx_clone.borrow_mut().take() {
                let _ = tx.send(());
            }
        }));
        ws.set_onopen(Some(onopen.as_ref().unchecked_ref()));
        std::mem::forget(onopen);
        open_rx
            .recv()
            .await
            .map_err(|_| IpcdError::Protocol("web socket open channel closed".to_owned()))?;

        // Outbound channel: bridge task reads from here and sends via WebSocket.
        let (out_tx, out_rx) = bounded::<String>(COMMAND_CAPACITY);
        // Inbound channel: onmessage callback pushes received text here.
        let (in_tx, in_rx) = bounded::<String>(EVENT_CAPACITY);

        // onmessage: forward received text to the inbound channel.
        let in_tx_clone = in_tx.clone();
        let onmessage: Closure<dyn FnMut(MessageEvent)> =
            Closure::wrap(Box::new(move |event: MessageEvent| {
                if let Ok(js_string) = event.data().dyn_into::<JsString>() {
                    let _ = in_tx_clone.try_send(js_string.into());
                }
            }));
        ws.set_onmessage(Some(onmessage.as_ref().unchecked_ref()));
        std::mem::forget(onmessage);

        // Send task: drain the outbound channel and send each message over the WebSocket.
        let ws_send = ws.clone();
        spawn_local(async move {
            while let Ok(msg) = out_rx.recv().await {
                if ws_send.send_with_str(&msg).is_err() {
                    break;
                }
            }
        });

        // Auth handshake: send Auth envelope, then wait for Pong.
        let auth_envelope = serialize(&WireEnvelope::new(UiToCore::Auth {
            token: token.unwrap_or("").to_owned(),
        }))?;
        out_tx
            .send(auth_envelope)
            .await
            .map_err(|e| IpcdError::Protocol(format!("auth send failed: {e}")))?;
        wait_for_pong(&in_rx).await?;

        // Create the CoreHandle with its command/query/event channels.
        let (command_tx, command_rx) = bounded(COMMAND_CAPACITY);
        let (query_tx, query_rx) = bounded(QUERY_CAPACITY);
        let (mut global_tx, global_rx) = broadcast(EVENT_CAPACITY);
        global_tx.set_overflow(true);
        let handle = CoreHandle::new(command_tx, query_tx, global_rx);

        // Bridge task: forward commands/queries to the WebSocket, and forward
        // inbound WebSocket messages to query replies, request events, or broadcasts.
        spawn_local(async move {
            run_browser_bridge(out_tx, in_rx, command_rx, query_rx, global_tx).await;
        });

        Ok(Self { handle })
    }

    pub fn handle(&self) -> &CoreHandle {
        &self.handle
    }

    pub fn into_handle(self) -> CoreHandle {
        self.handle
    }
}

/// Wait for a Pong reply on the inbound channel after sending Auth.
async fn wait_for_pong(in_rx: &Receiver<String>) -> Result<(), IpcdError> {
    while let Ok(text) = in_rx.recv().await {
        let envelope = match deserialize_core_to_ui(&text) {
            Ok(e) => e,
            Err(_) => continue,
        };
        match envelope.body {
            protocol::CoreToUi::Pong => return Ok(()),
            protocol::CoreToUi::Error { message } => return Err(IpcdError::Protocol(message)),
            _ => continue,
        }
    }
    Err(IpcdError::Protocol("web socket closed during auth".to_owned()))
}

/// Bridge between the browser WebSocket and the CoreHandle channels.
async fn run_browser_bridge(
    out_tx: Sender<String>,
    mut in_rx: Receiver<String>,
    mut command_rx: Receiver<CommandRequest>,
    mut query_rx: Receiver<QueryEnvelope>,
    global_tx: GlobalEventSender<protocol::GlobalEvent>,
) {
    let pending = Arc::new(Mutex::new(Pending::new()));
    let next_correlation = AtomicU64::new(1);

    loop {
        let command_fut = Box::pin(command_rx.recv());
        let query_fut = Box::pin(query_rx.recv());
        match future_select(command_fut, query_fut).await {
            Either::Left((Ok(command), query_fut)) => {
                if send_command(&out_tx, &pending, &next_correlation, command).await.is_err() {
                    break;
                }
                match future_select(query_fut, Box::pin(in_rx.recv())).await {
                    Either::Left((Ok(query), _inbound_fut)) => {
                        if send_query(&out_tx, &pending, &next_correlation, query).await.is_err() {
                            break;
                        }
                    }
                    Either::Right((Ok(inbound), _query_fut)) => {
                        if handle_inbound(&pending, &global_tx, &inbound).await.is_err() {
                            break;
                        }
                    }
                    _ => break,
                }
            }
            Either::Right((Ok(query), command_fut)) => {
                if send_query(&out_tx, &pending, &next_correlation, query).await.is_err() {
                    break;
                }
                match future_select(command_fut, Box::pin(in_rx.recv())).await {
                    Either::Left((Ok(command), _inbound_fut)) => {
                        if send_command(&out_tx, &pending, &next_correlation, command)
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                    Either::Right((Ok(inbound), _command_fut)) => {
                        if handle_inbound(&pending, &global_tx, &inbound).await.is_err() {
                            break;
                        }
                    }
                    _ => break,
                }
            }
            _ => break,
        }
    }

    drop(global_tx);
}

struct Pending {
    queries: HashMap<u64, protocol::QueryReplySender>,
    commands: HashMap<RequestId, protocol::RequestEventSender>,
}

impl Pending {
    fn new() -> Self {
        Self { queries: HashMap::new(), commands: HashMap::new() }
    }
}

async fn send_command(
    out_tx: &Sender<String>,
    pending: &Arc<Mutex<Pending>>,
    next_correlation: &AtomicU64,
    request: CommandRequest,
) -> Result<(), IpcdError> {
    let (envelope, events) = request.into_parts();
    let request_id = envelope.request_id();
    pending.lock().unwrap().commands.insert(request_id, events);
    let correlation = next_correlation.fetch_add(1, Ordering::Relaxed);
    let outbound = serialize(&WireEnvelope::new(UiToCore::Submit { correlation, envelope }))?;
    out_tx
        .send(outbound)
        .await
        .map_err(|e| IpcdError::Protocol(format!("command send failed: {e}")))?;
    Ok(())
}

async fn send_query(
    out_tx: &Sender<String>,
    pending: &Arc<Mutex<Pending>>,
    next_correlation: &AtomicU64,
    envelope: QueryEnvelope,
) -> Result<(), IpcdError> {
    let (query, reply) = envelope.into_parts();
    let correlation = next_correlation.fetch_add(1, Ordering::Relaxed);
    pending.lock().unwrap().queries.insert(correlation, reply);
    let outbound = serialize(&WireEnvelope::new(UiToCore::Query { correlation, query }))?;
    out_tx
        .send(outbound)
        .await
        .map_err(|e| IpcdError::Protocol(format!("query send failed: {e}")))?;
    Ok(())
}

async fn handle_inbound(
    pending: &Arc<Mutex<Pending>>,
    global_tx: &GlobalEventSender<protocol::GlobalEvent>,
    text: &str,
) -> Result<(), IpcdError> {
    let envelope = deserialize_core_to_ui(text)?;
    match envelope.body {
        protocol::CoreToUi::Pong => {}
        protocol::CoreToUi::OpenUrl { .. } => {}
        protocol::CoreToUi::GlobalEvent(event) => {
            let _ = global_tx.try_broadcast(event);
        }
        protocol::CoreToUi::QueryReply { correlation, reply } => {
            let mut map = pending.lock().unwrap();
            if let Some(sender) = map.queries.remove(&correlation) {
                deliver_query_reply(sender, reply);
            }
        }
        protocol::CoreToUi::RequestEvent { request_id, event } => {
            let terminal = event.is_terminal();
            let mut map = pending.lock().unwrap();
            if let Some(events) = map.commands.get(&request_id) {
                let _ = events.send(event);
                if terminal {
                    map.commands.remove(&request_id);
                }
            }
        }
        protocol::CoreToUi::Error { .. } => {}
    }
    Ok(())
}

fn deliver_query_reply(sender: protocol::QueryReplySender, reply: protocol::QueryReply) {
    match reply {
        protocol::QueryReply::Ok(result) => {
            let _ = sender.reply(result);
        }
        protocol::QueryReply::Failed(error) => {
            let _ = sender.fail(error);
        }
    }
}
