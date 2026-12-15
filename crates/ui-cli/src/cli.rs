use clap::Parser;

pub(crate) fn default_socket() -> std::path::PathBuf {
    ipc::default_socket_path()
}

#[derive(Parser, Debug)]
#[command(name = "unifs-cli", about = "Command-line interface for Unifs.", version = env!("CARGO_PKG_VERSION"))]
pub(crate) struct Cli {
    #[arg(long, global = true, env = "UNIFS_SOCKET", help = "Daemon socket path")]
    pub(crate) socket: Option<std::path::PathBuf>,

    #[arg(long, global = true, help = "Daemon auth token")]
    pub(crate) daemon_token: Option<String>,

    #[command(subcommand)]
    pub(crate) command: Option<Commands>,
}

pub(crate) fn resolve_daemon_token(
    flag: &Option<String>,
    read_env: impl FnOnce() -> Option<String>,
) -> Option<String> {
    flag.clone().or_else(read_env)
}

impl Cli {
    pub(crate) fn daemon_socket(&self) -> std::path::PathBuf {
        self.socket.clone().unwrap_or_else(default_socket)
    }

    pub(crate) fn resolved_daemon_token(&self) -> Option<String> {
        resolve_daemon_token(&self.daemon_token, || std::env::var("UNIFS_DAEMON_TOKEN").ok())
    }
}

#[derive(clap::Subcommand, Debug)]
pub(crate) enum Commands {
    SessionState,
    Accounts,
    Folder {
        #[arg(help = "Folder name (defaults to listing the root folder)")]
        name: Option<String>,
    },
    File {
        #[arg(help = "File name")]
        name: String,
    },
    Search {
        #[arg(help = "Search text")]
        text: String,
        #[arg(short, long, help = "Maximum number of results")]
        limit: Option<u32>,
    },
    StorageStats,
    Operations,
    RecoveryStatus,
    Settings,
    ConnectAccount {
        #[arg(help = "Provider: local or gdrive")]
        provider: String,
    },
    DisconnectAccount {
        #[arg(help = "Account display identifier")]
        identifier: String,
    },
    RemoveAccount {
        #[arg(help = "Account display identifier")]
        identifier: String,
    },
    CreateVault {
        #[arg(help = "Vault password")]
        password: String,
        #[arg(help = "Encryption mode: encrypted or plain")]
        encryption: String,
    },
    UnlockVault {
        #[arg(help = "Vault password")]
        password: String,
    },
    ChangePassword {
        #[arg(help = "Current password")]
        current: String,
        #[arg(help = "New password")]
        new: String,
    },
    SetEncryptionDefault {
        #[arg(help = "Encryption mode: encrypted or plain")]
        mode: String,
    },
    UploadFiles {
        #[arg(help = "Comma-separated local file paths")]
        paths: Vec<String>,
        #[arg(long, help = "Parent folder name (defaults to root)")]
        parent: Option<String>,
    },
    DownloadFile {
        #[arg(help = "File name")]
        name: String,
        #[arg(help = "Destination path")]
        destination: String,
    },
    CreateFolder {
        #[arg(help = "Folder name")]
        name: String,
        #[arg(help = "Parent folder name (defaults to root)")]
        parent: Option<String>,
    },
    Rename {
        #[arg(help = "Node name")]
        name: String,
        #[arg(help = "New name")]
        new_name: String,
    },
    Move {
        #[arg(help = "Node name")]
        name: String,
        #[arg(help = "New parent folder name")]
        new_parent: String,
    },
    ResolvePath {
        #[arg(help = "Path segments, e.g. Photos notes.txt")]
        path: Vec<String>,
    },
    Delete {
        #[arg(help = "Node name")]
        name: String,
    },
    CancelOperation {
        #[arg(help = "Target request UUID")]
        target_request_id: String,
    },
    Completions {
        #[arg(help = "Shell: bash, zsh, or fish")]
        shell: String,
    },
}

#[cfg(test)]
mod tests;
