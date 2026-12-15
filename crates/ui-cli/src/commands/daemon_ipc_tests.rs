use super::*;
use std::io;
use std::path::PathBuf;

#[test]
fn daemon_connect_error_message_maps_auth_failure() {
    let socket = PathBuf::from("/tmp/unifs.sock");
    let err = IpcdError::Protocol("authentication failed: invalid token".to_owned());
    let msg = daemon_connect_error_message(&socket, &err);
    assert!(msg.contains("/tmp/unifs.sock"));
    assert!(msg.contains("UNIFS_DAEMON_TOKEN"));
}

#[test]
fn daemon_connect_error_message_maps_connection_failure() {
    let socket = PathBuf::from("/tmp/unifs.sock");
    let err = IpcdError::Io(io::Error::new(io::ErrorKind::ConnectionRefused, "refused"));
    let msg = daemon_connect_error_message(&socket, &err);
    assert!(msg.contains("could not connect"));
    assert!(msg.contains("unifsd"));
}
