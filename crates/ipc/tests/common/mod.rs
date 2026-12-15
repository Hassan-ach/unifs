#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

static SOCKET_SEQ: AtomicU64 = AtomicU64::new(0);

use app::{SystemBrowser, SystemClock, SystemFiles, SystemRng, UnifsAppBuilder};
use credstore::MemoryCredStore;
use ipc::{bind_listener, Server};
use support::{AppConfig, Clock};

pub async fn spawn_server(
    expected_token: Option<String>,
) -> (PathBuf, tokio::task::JoinHandle<()>) {
    let credstore = Arc::new(MemoryCredStore::new());
    let app = UnifsAppBuilder::new()
        .with_config(AppConfig::defaults())
        .with_database_path(None)
        .with_clock(Arc::new(SystemClock) as Arc<dyn Clock>)
        .with_rng(Box::new(SystemRng))
        .with_credstore(credstore)
        .with_files(Arc::new(SystemFiles) as Arc<dyn app::LocalFiles>)
        .with_browser(Arc::new(SystemBrowser::new()) as Arc<dyn app::Browser>)
        .with_bus_capacity(16, 16, 16)
        .build()
        .expect("build test app");

    let n = SOCKET_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("unifs-ipc-{}-{n}.sock", std::process::id()));
    let listener = bind_listener(&path).expect("bind");
    let server = Server::new(app, listener, path.clone(), 64, expected_token);
    let handle = tokio::spawn(async move {
        let _ = server.run().await;
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    (path, handle)
}
