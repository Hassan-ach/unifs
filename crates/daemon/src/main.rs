use clap::Parser;
use std::path::PathBuf;

use app::UnifsAppBuilder;
use ipc::{default_socket_path, Server};

#[derive(Parser, Debug)]
#[command(name = "unifsd", about = "Unifs local daemon")]
struct Args {
    #[arg(long, short = 's', env = "UNIFS_SOCKET")]
    socket: Option<PathBuf>,

    #[arg(long, short = 't')]
    token: Option<String>,
}

fn init_logging() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .try_init();
}

fn build_app(data_dir: Option<PathBuf>) -> Result<app::UnifsApp, Box<dyn std::error::Error>> {
    let mut builder = UnifsAppBuilder::daemon();
    if let Some(dir) = data_dir {
        builder = builder.with_cache_dir(dir);
    }
    Ok(builder.build()?)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    run(Args::parse()).await
}

async fn run(args: Args) -> Result<(), Box<dyn std::error::Error>> {
    init_logging();

    let socket = args.socket.unwrap_or_else(default_socket_path);
    tracing::info!(socket = %socket.display(), "unifsd listening");

    let app = build_app(None)?;
    let token = args.token.or_else(|| std::env::var("UNIFS_DAEMON_TOKEN").ok());
    Server::bind(app, socket, 64, token)?.run().await.map_err(|e| format!("server: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests;
