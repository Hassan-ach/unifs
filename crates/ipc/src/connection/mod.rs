mod auth;
#[cfg(not(target_arch = "wasm32"))]
mod client;
#[cfg(not(target_arch = "wasm32"))]
mod guard;
mod protocol_errors;

#[cfg(not(target_arch = "wasm32"))]
pub use guard::ConnectionGuard;

pub(crate) use auth::constant_time_eq;
pub(crate) use protocol_errors::protocol_error_to_client_message;

#[cfg(not(target_arch = "wasm32"))]
pub use client::serve_connection;

#[cfg(test)]
mod tests;
