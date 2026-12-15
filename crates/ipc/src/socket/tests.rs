use super::*;

#[test]
fn default_socket_path_ends_with_sock() {
    let path = default_socket_path();
    assert_eq!(path.file_name().and_then(|n| n.to_str()), Some("unifs.sock"));
}

#[tokio::test]
async fn bind_listener_creates_socket_file() {
    let path = std::env::temp_dir().join(format!("unifs-bind-{}.sock", uuid::Uuid::new_v4()));
    let _listener = bind_listener(&path).expect("bind");
    assert!(path.exists());
    let _ = std::fs::remove_file(&path);
}
