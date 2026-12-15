#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use app::UnifsAppBuilder;
use ipc::Server;

static SOCKET_SEQ: AtomicU64 = AtomicU64::new(0);

pub async fn spawn_server(
    expected_token: Option<String>,
) -> (PathBuf, tokio::task::JoinHandle<()>) {
    let app =
        UnifsAppBuilder::in_memory().with_bus_capacity(16, 16, 16).build().expect("build test app");

    let n = SOCKET_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("unifs-ipc-{}-{n}.sock", std::process::id()));
    let server = Server::bind(app, path.clone(), 64, expected_token).expect("bind");
    let handle = tokio::spawn(async move {
        let _ = server.run().await;
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    (path, handle)
}
