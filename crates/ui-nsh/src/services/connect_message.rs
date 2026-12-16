use std::io::ErrorKind;

use crate::services::daemon::DaemonError;
use crate::services::transport::ConnectError;

pub fn for_daemon_connect(error: &DaemonError) -> String {
    match error {
        DaemonError::Transport(ConnectError::Ipcd(ipc_err)) => for_ipc_connect(ipc_err),
        DaemonError::NotConnected => "Not connected to the Unifs daemon.".to_owned(),
        DaemonError::Protocol(e) => format!("Daemon protocol error: {e}"),
        DaemonError::Ipcd(e) => for_ipc_connect(e),
    }
}

fn for_ipc_connect(error: &ipc::IpcdError) -> String {
    match error {
        ipc::IpcdError::Io(io) => match io.kind() {
            ErrorKind::NotFound | ErrorKind::ConnectionRefused => daemon_not_running_message(),
            ErrorKind::PermissionDenied => format!(
                "Cannot access the daemon socket at {} (permission denied).",
                ipc::default_socket_path().display()
            ),
            _ => format!("Cannot connect to the Unifs daemon: {io}"),
        },
        ipc::IpcdError::WebSocket(_) => daemon_not_running_message(),
        other => format!("Cannot connect to the Unifs daemon: {}", other.client_message()),
    }
}

fn daemon_not_running_message() -> String {
    format!(
        "The Unifs daemon is not running. Start it in a terminal with `cargo run -p daemon`, \
         then press Try again here.\n\nExpected socket: {}",
        ipc::default_socket_path().display()
    )
}
