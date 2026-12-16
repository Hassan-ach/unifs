#![allow(clippy::expect_used)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use app::UnifsAppBuilder;
use ipc::Server;
use protocol::{Query, QueryResult, SessionState};

static SOCKET_SEQ: AtomicU64 = AtomicU64::new(0);

fn next_socket() -> PathBuf {
    let n = SOCKET_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("unifs-ui-nsh-{}-{n}.sock", std::process::id()))
}

async fn spawn_daemon() -> (PathBuf, app::UnifsApp, tokio::task::JoinHandle<()>) {
    let app =
        UnifsAppBuilder::in_memory().with_bus_capacity(32, 32, 128).build().expect("build app");
    let path = next_socket();
    let server = Server::bind(app.handle(), path.clone(), 8).expect("bind");
    let handle = tokio::spawn(async move {
        let _ = server.run().await;
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    (path, app, handle)
}

#[tokio::test]
async fn run_query_session_state_via_daemon_client_helpers() {
    let (socket, _app, server) = spawn_daemon().await;
    let client = ui_nsh::services::daemon::DaemonClient::default();
    client.set_endpoint(ui_nsh::services::transport::Endpoint::Unix(socket.clone()));
    client.connect().await.expect("connect");

    let report =
        ui_nsh::services::protocol_ui::run_query(&client, Query::GetSessionState, |result| {
            match result {
                QueryResult::SessionState(report) => Ok(report),
                _ => Err("unexpected reply".to_owned()),
            }
        })
        .await
        .expect("session state");
    assert_eq!(report.state, SessionState::NoVault);

    server.abort();
    let _ = std::fs::remove_file(&socket);
}
