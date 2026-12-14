use clap::Parser;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use app::{SystemBrowser, SystemClock, SystemFiles, SystemRng, UnifsAppBuilder};
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use credstore::KeyringCredStore;
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
use credstore::MemoryCredStore;
use ipc::{tls::server_config, Server};
use support::{AppConfig, Clock};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
#[command(name = "unifsd", about = "Unifs local daemon")]
struct Args {
    #[arg(long, short = 'a', default_value = "127.0.0.1:8765")]
    addr: SocketAddr,

    #[arg(long, short = 't')]
    token: Option<String>,
}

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

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    init_logging();

    let listener = TcpListener::bind(args.addr).await?;
    tracing::info!(addr = %args.addr, "unifsd listening");

    let app = build_app(None)?;
    let token = args.token.or_else(|| std::env::var("UNIFS_DAEMON_TOKEN").ok());
    let tls_config = server_config().expect("TLS config");
    let server = Server::new(app, listener, 64, token).with_tls(tls_config);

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
