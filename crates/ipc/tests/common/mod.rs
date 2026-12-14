#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::SocketAddr;
use std::sync::Arc;

use app::{SystemBrowser, SystemClock, SystemFiles, SystemRng, UnifsAppBuilder};
use credstore::MemoryCredStore;
use ipc::{server_config, Server};
use support::{AppConfig, Clock};

pub async fn spawn_tls_server(
    expected_token: Option<String>,
) -> (SocketAddr, tokio::task::JoinHandle<()>) {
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

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("local addr");
    let server = Server::new(app, listener, 64, expected_token)
        .with_tls(server_config().expect("tls config"));
    let handle = tokio::spawn(async move {
        let _ = server.run().await;
    });
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    (addr, handle)
}
