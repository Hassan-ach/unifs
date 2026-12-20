use std::io;

use super::*;

fn socket_path() -> PathBuf {
    std::env::temp_dir().join(format!("unifs-socket-{}.sock", uuid::Uuid::new_v4()))
}

#[test]
fn default_socket_path_ends_with_sock() {
    let path = default_socket_path();
    assert_eq!(path.file_name().and_then(|n| n.to_str()), Some("unifs.sock"));
}

#[tokio::test]
async fn bind_listener_creates_socket_file() {
    let path = socket_path();
    let _listener = bind_listener(&path).expect("bind");
    assert!(path.exists());
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn bind_listener_refuses_a_live_socket() {
    let path = socket_path();
    let _listener = bind_listener(&path).expect("bind");
    let error = bind_listener(&path).expect_err("a live socket must not be stolen");
    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    assert!(error.to_string().contains("a daemon is already listening on"));
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn bind_listener_replaces_a_stale_socket() {
    let path = socket_path();
    let listener = bind_listener(&path).expect("bind");
    drop(listener);
    assert!(path.exists());
    let _listener = bind_listener(&path).expect("stale socket should be replaced");
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn remove_socket_if_owned_removes_the_owned_socket() {
    let path = socket_path();
    let _listener = bind_listener(&path).expect("bind");
    let identity = socket_identity(&path).expect("identity");
    remove_socket_if_owned(&path, identity).expect("remove");
    assert!(!path.exists());
}

#[tokio::test]
async fn remove_socket_if_owned_leaves_a_replaced_socket() {
    let path = socket_path();
    let first = bind_listener(&path).expect("bind first");
    let first_identity = socket_identity(&path).expect("first identity");
    std::fs::remove_file(&path).expect("unlink first socket");
    let _second = bind_listener(&path).expect("bind second");
    let second_identity = socket_identity(&path).expect("second identity");
    assert_ne!(first_identity, second_identity);
    remove_socket_if_owned(&path, first_identity).expect("remove");
    assert!(path.exists(), "a socket owned by another listener must survive");
    assert_eq!(socket_identity(&path).expect("identity"), second_identity);
    drop(first);
    let _ = std::fs::remove_file(&path);
}
