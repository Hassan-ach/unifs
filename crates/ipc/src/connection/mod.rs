mod auth;
mod client;
mod guard;
mod protocol_errors;

pub use client::serve_connection;
pub use guard::ConnectionGuard;

pub(crate) use auth::constant_time_eq;
pub(crate) use protocol_errors::protocol_error_to_client_message;

#[cfg(test)]
mod tests;
