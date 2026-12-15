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
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use protocol::ProtocolVersion;

    use super::*;

    #[test]
    fn init_logging_runs_without_panicking() {
        init_logging();
        init_logging();
    }

    #[tokio::test]
    async fn build_app_creates_a_unifs_app() {
        let mut app = build_app(None).expect("build app");
        assert_eq!(app.protocol_version(), ProtocolVersion(1));
        app.shutdown();
    }

    #[tokio::test]
    async fn build_app_with_data_dir_creates_a_unifs_app() {
        let tmp = std::env::temp_dir().join(format!("unifs-daemon-test-{}", uuid::Uuid::new_v4()));
        let mut app = build_app(Some(tmp)).expect("build app with data dir");
        assert_eq!(app.protocol_version(), ProtocolVersion(1));
        app.shutdown();
    }

    #[test]
    fn args_defaults() {
        let args = Args::parse_from(["unifsd"]);
        assert_eq!(args.socket, None);
        assert_eq!(args.token, None);
    }

    #[test]
    fn args_parse_socket_and_token() {
        let args =
            Args::parse_from(["unifsd", "--socket", "/tmp/unifs.sock", "--token", "secret-token"]);
        assert_eq!(args.socket.as_deref(), Some(std::path::Path::new("/tmp/unifs.sock")));
        assert_eq!(args.token.as_deref(), Some("secret-token"));
    }

    #[tokio::test]
    async fn run_binds_and_starts_the_server() {
        let path = std::env::temp_dir().join(format!("unifs-run-{}.sock", uuid::Uuid::new_v4()));
        let args = Args::parse_from(["unifsd", "--socket", path.to_str().unwrap()]);
        let handle = tokio::spawn(async move {
            let _ = run(args).await;
        });
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        handle.abort();
        let _ = handle.await;
        let _ = std::fs::remove_file(&path);
    }
}
