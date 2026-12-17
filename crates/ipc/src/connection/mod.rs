#[cfg(not(target_arch = "wasm32"))]
mod client;
#[cfg(not(target_arch = "wasm32"))]
mod guard;
mod protocol_errors;

#[cfg(not(target_arch = "wasm32"))]
pub use guard::ConnectionGuard;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) const MAX_MESSAGE_SIZE: usize = 1_048_576;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn websocket_config() -> tokio_tungstenite::tungstenite::protocol::WebSocketConfig {
    tokio_tungstenite::tungstenite::protocol::WebSocketConfig {
        max_message_size: Some(MAX_MESSAGE_SIZE),
        max_frame_size: Some(MAX_MESSAGE_SIZE),
        ..Default::default()
    }
}

pub(crate) use protocol_errors::protocol_error_to_client_message;

#[cfg(not(target_arch = "wasm32"))]
pub use client::serve_connection;

#[cfg(test)]
mod tests;
