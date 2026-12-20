use clap::Parser;
use std::fs::File;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use app::{bootstrap_daemon, data_dir};
use ipc::socket::{remove_socket_if_owned, socket_identity};
use ipc::{default_socket_path, IpcdError, Server, TcpServer};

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

fn file_log_layer<S>(
    dir: &Path,
) -> std::io::Result<(impl tracing_subscriber::Layer<S>, logging::WorkerGuard)>
where
    S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
{
    create_private_dir(dir)?;
    let (writer, guard) = logging::non_blocking(dir)?;
    let layer = tracing_subscriber::fmt::layer()
        .event_format(logging::JsonEventFormatter)
        .with_writer(writer)
        .with_ansi(false);
    Ok((layer, guard))
}

fn init_logging(data_dir: &Path) -> std::io::Result<logging::WorkerGuard> {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;

    let (file_layer, guard) = file_log_layer(&data_dir.join("logs"))?;
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let stderr_layer =
        tracing_subscriber::fmt::layer().with_writer(std::io::stderr).with_ansi(false);
    let _ =
        tracing_subscriber::registry().with(filter).with(stderr_layer).with(file_layer).try_init();
    Ok(guard)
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

fn create_private_dir(data_dir: &Path) -> std::io::Result<()> {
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
    create_private_dir(data_dir)?;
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

type ListenerRun = (&'static str, Result<(), IpcdError>);

fn describe_listener_exit(joined: Option<Result<ListenerRun, tokio::task::JoinError>>) -> String {
    match joined {
        Some(Ok((name, Ok(())))) => format!("{name} listener stopped unexpectedly"),
        Some(Ok((name, Err(error)))) => format!("{name} listener failed: {error}"),
        Some(Err(error)) => format!("listener task failed: {error}"),
        None => "all listeners stopped".to_owned(),
    }
}

async fn run(args: Args) -> Result<(), Box<dyn std::error::Error>> {
    let socket = args.socket.unwrap_or_else(default_socket_path);
    let data_dir = args.data_dir.unwrap_or_else(data_dir);

    let _log_guard = init_logging(&data_dir)?;
    let _instance_lock = acquire_instance_lock(&data_dir)?;
    let bootstrap = bootstrap_daemon(&data_dir)?;
    let app = bootstrap.app;
    if let Some(report) = recover_interrupted(&app) {
        if report.errors > 0 {
            tracing::warn!(?report, "interrupted-operation recovery finished with errors");
        } else if report != app::RecoveryReport::default() {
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

    let mut listeners = tokio::task::JoinSet::new();
    listeners.spawn(async move { ("unix ipc", server.run().await) });

    if let Some(listen_addr) = args.ws_listen {
        let addr = SocketAddr::from_str(&listen_addr)
            .map_err(|e| format!("invalid ws-listen address {listen_addr}: {e}"))?;
        validate_ws_listen(addr, args.ws_allow_remote)?;
        let tcp_server = TcpServer::bind(handle, addr, 64, args.ws_allow_origin).await?;
        let tcp_addr = tcp_server.addr();
        listeners.spawn(async move { ("tcp websocket", tcp_server.run().await) });
        tracing::info!(addr = %tcp_addr, "unifsd websocket listening");
    }

    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let listener_failure = tokio::select! {
        _ = tokio::signal::ctrl_c() => None,
        _ = terminate.recv() => None,
        joined = listeners.join_next() => Some(describe_listener_exit(joined)),
    };

    match &listener_failure {
        Some(message) => tracing::error!(error = %message, "listener stopped, shutting down"),
        None => tracing::info!("shutdown signal received, stopping servers"),
    }

    listeners.shutdown().await;

    if let Err(error) = remove_socket_if_owned(&socket_path, identity) {
        tracing::warn!(error = %error, "could not remove the socket file");
    }

    match listener_failure {
        Some(message) => Err(message.into()),
        None => Ok(()),
    }
}

mod logging;

#[cfg(test)]
mod tests;
