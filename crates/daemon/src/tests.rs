#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use app::bootstrap_daemon;
use protocol::ProtocolVersion;

use super::*;

#[test]
fn init_logging_runs_without_panicking() {
    let tmp = std::env::temp_dir().join(format!("unifs-logging-init-{}", uuid::Uuid::new_v4()));
    let guard = init_logging(&tmp).expect("logging");
    let second = init_logging(&tmp).expect("logging again");
    drop(second);
    drop(guard);
    assert!(tmp.join("logs").is_dir());
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn file_log_layer_writes_json_events_with_their_fields() {
    use tracing_subscriber::layer::SubscriberExt;

    let tmp = std::env::temp_dir().join(format!("unifs-logging-file-{}", uuid::Uuid::new_v4()));
    let logs = tmp.join("logs");
    let (layer, guard) = file_log_layer(&logs).expect("file layer");
    let subscriber = tracing_subscriber::registry().with(layer);
    tracing::subscriber::with_default(subscriber, || {
        tracing::info!(request_id = "req-42", "upload started");
    });
    drop(guard);
    let contents = std::fs::read_to_string(logs.join("unifsd.jsonl")).expect("log file");
    let line = contents.lines().next().expect("log line");
    let value: serde_json::Value = serde_json::from_str(line).expect("json line");
    assert_eq!(value["fields"]["message"], "upload started");
    assert_eq!(value["fields"]["request_id"], "req-42");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[cfg(unix)]
#[test]
fn file_log_layer_creates_the_log_directory_as_private() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = std::env::temp_dir().join(format!("unifs-logging-mode-{}", uuid::Uuid::new_v4()));
    let logs = tmp.join("logs");
    let (_layer, guard) =
        file_log_layer::<tracing_subscriber::Registry>(&logs).expect("file layer");
    drop(guard);
    let mode = std::fs::metadata(&logs).expect("logs dir").permissions().mode() & 0o777;
    assert_eq!(mode, 0o700);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn instance_lock_refuses_a_second_holder() {
    let tmp = std::env::temp_dir().join(format!("unifs-lock-test-{}", uuid::Uuid::new_v4()));
    let first = acquire_instance_lock(&tmp).expect("first lock");
    assert!(tmp.join("unifsd.lock").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&tmp).expect("data dir").permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
    }
    let error = acquire_instance_lock(&tmp).expect_err("second lock must be refused");
    assert!(
        error.to_string().contains("another unifsd is already running"),
        "unexpected error: {error}"
    );
    drop(first);
    acquire_instance_lock(&tmp).expect("lock succeeds after the first holder is dropped");
    let _ = std::fs::remove_dir_all(&tmp);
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

#[cfg(unix)]
#[tokio::test]
async fn bootstrap_daemon_restricts_data_directory_and_database_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = std::env::temp_dir().join(format!("unifs-perm-test-{}", uuid::Uuid::new_v4()));
    let mut result = bootstrap_daemon(&tmp).expect("bootstrap daemon");
    let dir_mode = std::fs::metadata(&tmp).expect("data dir").permissions().mode() & 0o777;
    assert_eq!(dir_mode, 0o700);
    let database = tmp.join("unifs.sqlite");
    let db_mode = std::fs::metadata(&database).expect("database").permissions().mode() & 0o777;
    assert_eq!(db_mode, 0o600);
    result.app.shutdown();
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn args_defaults() {
    let args = Args::parse_from(["unifsd"]);
    assert_eq!(args.socket, None);
    assert_eq!(args.data_dir, None);
    assert!(!args.ws_allow_remote);
    assert!(args.ws_allow_origin.is_empty());
}

#[test]
fn args_collects_repeated_ws_allow_origins() {
    let args = Args::parse_from([
        "unifsd",
        "--ws-allow-origin",
        "http://one.example",
        "--ws-allow-origin",
        "http://two.example",
    ]);
    assert_eq!(args.ws_allow_origin, ["http://one.example", "http://two.example"]);
}

#[test]
fn ws_listen_accepts_loopback_addresses() {
    for addr in ["127.0.0.1:9000", "[::1]:9000"] {
        let addr = addr.parse().expect("socket address");
        assert!(validate_ws_listen(addr, false).is_ok(), "{addr} should be accepted");
    }
}

#[test]
fn ws_listen_refuses_non_loopback_without_the_flag() {
    let addr = "0.0.0.0:9000".parse().expect("socket address");
    let error = validate_ws_listen(addr, false).expect_err("non-loopback bind must be refused");
    assert!(error.contains("--ws-allow-remote"), "unexpected error: {error}");
}

#[test]
fn ws_listen_accepts_non_loopback_with_the_flag() {
    let addr = "0.0.0.0:9000".parse().expect("socket address");
    assert!(validate_ws_listen(addr, true).is_ok());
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

#[test]
fn listener_exit_describes_a_stopped_listener() {
    assert_eq!(
        describe_listener_exit(Some(Ok(("unix ipc", Ok(()))))),
        "unix ipc listener stopped unexpectedly"
    );
}

#[test]
fn listener_exit_describes_a_failed_listener() {
    let message =
        describe_listener_exit(Some(Ok(("tcp websocket", Err(IpcdError::ChannelClosed)))));
    assert_eq!(message, "tcp websocket listener failed: channel closed");
}

#[tokio::test]
async fn run_binds_and_starts_the_server() {
    let socket = std::env::temp_dir().join(format!("unifs-run-{}.sock", uuid::Uuid::new_v4()));
    let data = std::env::temp_dir().join(format!("unifs-run-data-{}", uuid::Uuid::new_v4()));
    let args = Args::parse_from([
        "unifsd",
        "--socket",
        socket.to_str().unwrap(),
        "--data-dir",
        data.to_str().unwrap(),
    ]);
    let handle = tokio::spawn(async move {
        let _ = run(args).await;
    });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    handle.abort();
    let _ = handle.await;
    let _ = std::fs::remove_file(&socket);
    let _ = std::fs::remove_dir_all(&data);
}
