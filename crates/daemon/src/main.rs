use clap::Parser;
use std::fs::File;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use app::{bootstrap_daemon, data_dir};
use ipc::socket::{remove_socket_if_owned, socket_identity};
use ipc::{default_socket_path, Server, TcpServer};

#[derive(Parser, Debug)]
#[command(name = "unifsd", about = "Unifs local daemon")]
struct Args {
    #[arg(long, short = 's', env = "UNIFS_SOCKET")]
    socket: Option<PathBuf>,

    #[arg(long, short = 'd', env = "UNIFS_DATA_DIR")]
    data_dir: Option<PathBuf>,

    #[arg(long, env = "UNIFS_WS_LISTEN")]
    ws_listen: Option<String>,

    #[arg(long)]
    ws_allow_remote: bool,

    #[arg(long, value_name = "ORIGIN")]
    ws_allow_origin: Vec<String>,
}

fn validate_ws_listen(addr: SocketAddr, allow_remote: bool) -> Result<(), String> {
    if allow_remote || addr.ip().is_loopback() {
        return Ok(());
    }
    Err(format!("--ws-listen {addr} is not a loopback address; pass --ws-allow-remote to bind it"))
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

fn recover_interrupted(app: &app::UnifsApp) -> Option<app::RecoveryReport> {
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
                let Ok(runtime) = runtime else {
                    tracing::error!("could not start the recovery runtime");
                    return None;
                };
                match runtime.block_on(app.recover_interrupted()) {
                    Ok(report) => Some(report),
                    Err(error) => {
                        tracing::error!(error = %error, "interrupted-operation recovery failed");
                        None
                    }
                }
            })
            .join()
            .ok()
            .flatten()
    })
}

fn create_lock_dir(data_dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(data_dir)
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(data_dir)
    }
}

fn acquire_instance_lock(data_dir: &Path) -> Result<File, Box<dyn std::error::Error>> {
    create_lock_dir(data_dir)?;
    let lock_path = data_dir.join("unifsd.lock");
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(std::fs::TryLockError::WouldBlock) => {
            Err(format!("another unifsd is already running for {}", data_dir.display()).into())
        }
        Err(std::fs::TryLockError::Error(error)) => Err(error.into()),
    }
}

async fn run(args: Args) -> Result<(), Box<dyn std::error::Error>> {
    init_logging();

    let socket = args.socket.unwrap_or_else(default_socket_path);
    let data_dir = args.data_dir.unwrap_or_else(data_dir);

    let _instance_lock = acquire_instance_lock(&data_dir)?;
    let bootstrap = bootstrap_daemon(&data_dir)?;
    let app = bootstrap.app;
    if let Some(report) = recover_interrupted(&app) {
        if report != app::RecoveryReport::default() {
            tracing::info!(?report, "recovered interrupted operations");
        }
    }
    let handle = app.handle();

    let socket_path = socket.clone();
    let server = Server::bind(handle.clone(), socket, 64)?;
    let identity = socket_identity(&socket_path)?;

    tracing::info!(
        socket = %socket_path.display(),
        data_dir = %data_dir.display(),
        "unifsd listening"
    );

    let server_handle = tokio::spawn(async move {
        let _ = server.run().await;
    });

    let mut tcp_handle = None;
    if let Some(listen_addr) = args.ws_listen {
        let addr = SocketAddr::from_str(&listen_addr)
            .map_err(|e| format!("invalid ws-listen address {listen_addr}: {e}"))?;
        validate_ws_listen(addr, args.ws_allow_remote)?;
        let tcp_server = TcpServer::bind(handle, addr, 64, args.ws_allow_origin).await?;
        let tcp_addr = tcp_server.addr();
        let tcp_server_handle = tokio::spawn(async move {
            let _ = tcp_server.run().await;
        });
        tcp_handle = Some((tcp_addr, tcp_server_handle));
        tracing::info!(addr = %tcp_addr, "unifsd websocket listening");
    }

    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {},
        _ = terminate.recv() => {},
    }

    tracing::info!("shutdown signal received, stopping servers");
    server_handle.abort();
    let _ = server_handle.await;
    if let Some((_addr, handle)) = tcp_handle {
        handle.abort();
        let _ = handle.await;
    }
    if let Err(error) = remove_socket_if_owned(&socket_path, identity) {
        tracing::warn!(error = %error, "could not remove the socket file");
    }

    Ok(())
}

#[cfg(test)]
mod tests;
