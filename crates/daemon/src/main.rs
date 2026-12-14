use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use app::{UnifsAppBuilder, SystemBrowser, SystemClock, SystemFiles, SystemRng};
use credstore::MemoryCredStore;
use ipc::Server;
use support::{AppConfig, Clock};
use tokio::net::TcpListener;

fn build_app(data_dir: Option<PathBuf>) -> app::UnifsApp {
    let config = AppConfig::defaults();
    let credstore = Arc::new(MemoryCredStore::new());
    let mut builder = UnifsAppBuilder::new()
        .with_config(config)
        .with_database_path(None)
        .with_clock(Arc::new(SystemClock) as Arc<dyn Clock>)
        .with_rng(Box::new(SystemRng))
        .with_credstore(credstore)
        .with_files(Arc::new(SystemFiles) as Arc<dyn app::LocalFiles>)
        .with_browser(Arc::new(SystemBrowser::new()) as Arc<dyn app::Browser>)
        .with_bus_capacity(128, 128, 512);

    if let Some(dir) = data_dir {
        builder = builder.with_cache_dir(dir);
    }

    builder.build().expect("build unifs app")
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let addr: SocketAddr = "127.0.0.1:8765".parse().expect("parse socket address");
    let listener = TcpListener::bind(addr).await.expect("bind tcp listener");

    let app = build_app(None);
    let server = Server::new(app, listener);
    server.run().await.expect("ipc server");

    Ok(())
}
