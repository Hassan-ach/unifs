#![allow(clippy::unwrap_used, clippy::expect_used)]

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
    let mut result = bootstrap_daemon(&tmp).expect("bootstrap daemon");
    assert_eq!(result.app.protocol_version(), ProtocolVersion(1));
    result.app.shutdown();
}

#[tokio::test]
async fn bootstrap_daemon_creates_database_file() {
    let tmp = std::env::temp_dir().join(format!("unifs-db-test-{}", uuid::Uuid::new_v4()));
    let _result = bootstrap_daemon(&tmp).expect("bootstrap daemon");
    let database = tmp.join("unifs.sqlite");
    assert!(database.exists(), "database file should be created at {database:?}");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn args_defaults() {
    let args = Args::parse_from(["unifsd"]);
    assert_eq!(args.socket, None);
    assert_eq!(args.data_dir, None);
}

#[test]
fn args_parse_socket_and_data_dir() {
    let args = Args::parse_from([
        "unifsd",
        "--socket",
        "/tmp/unifs.sock",
        "--data-dir",
        "/tmp/unifs-data",
    ]);
    assert_eq!(args.socket.as_deref(), Some(std::path::Path::new("/tmp/unifs.sock")));
    assert_eq!(args.data_dir.as_deref(), Some(std::path::Path::new("/tmp/unifs-data")));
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
