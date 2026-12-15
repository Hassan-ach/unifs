use clap::Parser;
use std::path::PathBuf;

use app::{bootstrap_daemon, data_dir};
use ipc::{default_socket_path, Server};

#[derive(Parser, Debug)]
#[command(name = "unifsd", about = "Unifs local daemon")]
struct Args {
    #[arg(long, short = 's', env = "UNIFS_SOCKET")]
    socket: Option<PathBuf>,

    #[arg(long, short = 'd', env = "UNIFS_DATA_DIR")]
    data_dir: Option<PathBuf>,

    #[arg(long, short = 't', env = "UNIFS_DAEMON_TOKEN")]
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

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    run(Args::parse()).await
}

async fn run(args: Args) -> Result<(), Box<dyn std::error::Error>> {
    init_logging();

    let socket = args.socket.unwrap_or_else(default_socket_path);
    let data_dir = args.data_dir.unwrap_or_else(data_dir);

    let token_source = args.token.or_else(|| std::env::var("UNIFS_DAEMON_TOKEN").ok());
    let bootstrap = bootstrap_daemon(&data_dir, token_source.as_deref())?;
    let app = bootstrap.app;
    let token = bootstrap.token;

    if token_source.is_none() {
        eprintln!("unifsd daemon token: {token}");
        eprintln!("  Pass --token or set UNIFS_DAEMON_TOKEN to reuse this token across restarts.");
    }

    tracing::info!(
        socket = %socket.display(),
        data_dir = %data_dir.display(),
        "unifsd listening"
    );

    let socket_path = socket.clone();
    let server = Server::bind(app, socket, 64, Some(token))?;

    let server_handle = tokio::spawn(async move {
        let _ = server.run().await;
    });

    let mut terminate =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {},
        _ = terminate.recv() => {},
    }

    tracing::info!("shutdown signal received, stopping server");
    server_handle.abort();
    let _ = server_handle.await;
    let _ = std::fs::remove_file(&socket_path);

    Ok(())
}

#[cfg(test)]
mod tests;
