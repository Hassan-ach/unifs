use super::*;

use std::io;

#[test]
fn client_message_covers_all_variants() {
    assert_eq!(
        IpcdError::Io(io::Error::new(io::ErrorKind::NotFound, "missing")).client_message(),
        "server I/O error"
    );
    let ws_err = tokio_tungstenite::tungstenite::Error::Io(io::Error::new(
        io::ErrorKind::NotFound,
        "missing",
    ));
    assert_eq!(IpcdError::WebSocket(ws_err.to_string()).client_message(), "connection error");
    assert_eq!(IpcdError::App("boom".to_owned()).client_message(), "boom");
}
