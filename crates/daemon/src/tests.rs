#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use protocol::ProtocolVersion;

use super::*;

#[test]
fn init_logging_runs_without_panicking() {
    init_logging();
    init_logging();
}

#[tokio::test]
async fn build_app_creates_a_unifs_app() {
    let mut app = build_app(None).expect("build app");
    assert_eq!(app.protocol_version(), ProtocolVersion(1));
    app.shutdown();
}

#[tokio::test]
async fn build_app_with_data_dir_creates_a_unifs_app() {
    let tmp = std::env::temp_dir().join(format!("unifs-daemon-test-{}", uuid::Uuid::new_v4()));
    let mut app = build_app(Some(tmp)).expect("build app with data dir");
    assert_eq!(app.protocol_version(), ProtocolVersion(1));
    app.shutdown();
}

#[test]
fn args_defaults() {
    let args = Args::parse_from(["unifsd"]);
    assert_eq!(args.socket, None);
    assert_eq!(args.token, None);
}

#[test]
fn args_parse_socket_and_token() {
    let args =
        Args::parse_from(["unifsd", "--socket", "/tmp/unifs.sock", "--token", "secret-token"]);
    assert_eq!(args.socket.as_deref(), Some(std::path::Path::new("/tmp/unifs.sock")));
    assert_eq!(args.token.as_deref(), Some("secret-token"));
}

#[tokio::test]
async fn run_binds_and_starts_the_server() {
    let path = std::env::temp_dir().join(format!("unifs-run-{}.sock", uuid::Uuid::new_v4()));
    let args = Args::parse_from(["unifsd", "--socket", path.to_str().unwrap()]);
    let handle = tokio::spawn(async move {
        let _ = run(args).await;
    });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    handle.abort();
    let _ = handle.await;
    let _ = std::fs::remove_file(&path);
}
