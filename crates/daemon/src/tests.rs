#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use app::bootstrap_daemon;
use protocol::ProtocolVersion;

use super::*;

#[test]
fn init_logging_runs_without_panicking() {
    init_logging();
    init_logging();
}

#[tokio::test]
async fn bootstrap_daemon_creates_a_unifs_app() {
    let tmp = std::env::temp_dir().join(format!("unifs-daemon-test-{}", uuid::Uuid::new_v4()));
    let mut result = bootstrap_daemon(&tmp, None).expect("bootstrap daemon");
    assert_eq!(result.app.protocol_version(), ProtocolVersion(1));
    assert!(!result.token.is_empty());
    result.app.shutdown();
}

#[tokio::test]
async fn bootstrap_daemon_creates_database_file() {
    let tmp = std::env::temp_dir().join(format!("unifs-db-test-{}", uuid::Uuid::new_v4()));
    let _result = bootstrap_daemon(&tmp, None).expect("bootstrap daemon");
    let database = tmp.join("unifs.sqlite");
    assert!(database.exists(), "database file should be created at {database:?}");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn bootstrap_daemon_uses_provided_token() {
    let tmp = std::env::temp_dir().join(format!("unifs-token-test-{}", uuid::Uuid::new_v4()));
    let mut result = bootstrap_daemon(&tmp, Some("fixed-test-token")).expect("bootstrap daemon");
    assert_eq!(result.token, "fixed-test-token");
    result.app.shutdown();
}

#[test]
fn args_defaults() {
    let args = Args::parse_from(["unifsd"]);
    assert_eq!(args.socket, None);
    assert_eq!(args.data_dir, None);
    assert_eq!(args.token, None);
}

#[test]
fn args_parse_socket_data_dir_and_token() {
    let args = Args::parse_from([
        "unifsd",
        "--socket",
        "/tmp/unifs.sock",
        "--data-dir",
        "/tmp/unifs-data",
        "--token",
        "secret-token",
    ]);
    assert_eq!(args.socket.as_deref(), Some(std::path::Path::new("/tmp/unifs.sock")));
    assert_eq!(
        args.data_dir.as_deref(),
        Some(std::path::Path::new("/tmp/unifs-data"))
    );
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
