use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::path::PathBuf;
use std::sync::Arc;

use app::{SystemBrowser, SystemClock, SystemFiles, SystemRng, UnifsAppBuilder};
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use credstore::KeyringCredStore;
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
use credstore::MemoryCredStore;
use ipc::Server;
use support::{AppConfig, Clock};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

fn init_logging() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .try_init();
}

fn default_credstore() -> Arc<dyn credstore::CredStore> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        Arc::new(KeyringCredStore::new())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        Arc::new(MemoryCredStore::new())
    }
}

fn build_app(data_dir: Option<PathBuf>) -> Result<app::UnifsApp, Box<dyn std::error::Error>> {
    let config = AppConfig::defaults();
    let credstore = default_credstore();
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

    Ok(builder.build()?)
}

fn default_addr() -> SocketAddr {
    SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(127, 0, 0, 1), 8765))
}

fn listen_addr() -> SocketAddr {
    std::env::var("UNIFS_DAEMON_ADDR")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(default_addr)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    init_logging();
    let addr = listen_addr();
    let listener = TcpListener::bind(addr).await?;
    tracing::info!(addr = %addr, "unifsd listening");

    let app = build_app(None)?;
    let expected_token = std::env::var("UNIFS_DAEMON_TOKEN").ok();
    let server = Server::new(app, listener, 64, expected_token);

    let shutdown = tokio::signal::ctrl_c();
    tokio::pin!(shutdown);

    tokio::select! {
        result = server.run() => {
            tracing::error!("ipc server exited: {result:?}");
            result?;
        }
        _ = shutdown => {
            tracing::info!("shutdown signal received, exiting");
        }
    }

    Ok(())
}
