use clap::Parser;
use protocol::{JournalKind, JournalState, LogLevel};

pub(crate) fn default_socket() -> std::path::PathBuf {
    ipc::default_socket_path()
}

#[derive(Parser, Debug)]
#[command(name = "unifs-cli", about = "Command-line interface for Unifs.", version = env!("CARGO_PKG_VERSION"))]
pub(crate) struct Cli {
    #[arg(long, global = true, env = "UNIFS_SOCKET", help = "Daemon socket path")]
    pub(crate) socket: Option<std::path::PathBuf>,

    #[command(subcommand)]
    pub(crate) command: Option<Commands>,
}

impl Cli {
    pub(crate) fn daemon_socket(&self) -> std::path::PathBuf {
        self.socket.clone().unwrap_or_else(default_socket)
    }
}

#[derive(clap::Subcommand, Debug)]
pub(crate) enum Commands {
    #[command(about = "Manage connected storage accounts")]
    Account {
        #[command(subcommand)]
        action: AccountAction,
    },
    #[command(about = "Manage the Unifs vault")]
    Vault {
        #[command(subcommand)]
        action: VaultAction,
    },
    #[command(about = "Manage recovery keys and recovery unlock")]
    Recovery {
        #[command(subcommand)]
        action: RecoveryAction,
    },
    #[command(about = "Inspect daemon session state")]
    Session {
        #[command(subcommand)]
        action: SessionAction,
    },
    #[command(about = "Browse and create folders")]
    Folder {
        #[command(subcommand)]
        action: FolderAction,
    },
    #[command(about = "Inspect, upload, and download files")]
    File {
        #[command(subcommand)]
        action: FileAction,
    },
    #[command(about = "Operate on files and folders")]
    Node {
        #[command(subcommand)]
        action: NodeAction,
    },
    #[command(about = "View and update settings")]
    Settings {
        #[command(subcommand)]
        action: SettingsAction,
    },
    #[command(about = "Inspect storage usage")]
    Storage {
        #[command(subcommand)]
        action: StorageAction,
    },
    #[command(about = "List and cancel active operations")]
    Operation {
        #[command(subcommand)]
        action: OperationAction,
    },
    #[command(about = "Inspect the operation journal")]
    Journal {
        #[arg(long, default_value_t = 10, help = "Maximum number of entries to list")]
        limit: u32,
        #[arg(
            long,
            value_parser = parse_journal_kind,
            help = "Filter by journal kind (e.g. upload, delete, migration)"
        )]
        kind: Option<JournalKind>,
        #[arg(
            long,
            value_parser = parse_journal_state,
            help = "Filter by journal state: pending, applied, failed"
        )]
        state: Option<JournalState>,
    },
    #[command(about = "Inspect daemon logs")]
    Logs {
        #[arg(long, default_value_t = 50, help = "Maximum number of log lines to list")]
        limit: u32,
        #[arg(
            long,
            value_parser = parse_log_level,
            help = "Minimum level to show: trace, debug, info, warn, error"
        )]
        level: Option<LogLevel>,
        #[arg(long, help = "Only show lines containing this text")]
        grep: Option<String>,
    },
    #[command(about = "Generate shell completion scripts")]
    Completions {
        #[arg(help = "Shell: bash, zsh, or fish")]
        shell: String,
    },
}

#[derive(clap::Subcommand, Debug)]
pub(crate) enum AccountAction {
    List,
    Connect {
        #[arg(help = "Provider: local or gdrive")]
        provider: String,
    },
    Disconnect {
        #[arg(help = "Account display identifier")]
        identifier: String,
    },
    Remove {
        #[arg(help = "Account display identifier")]
        identifier: String,
    },
}

#[derive(clap::Subcommand, Debug)]
pub(crate) enum VaultAction {
    Create {
        #[arg(help = "Vault password")]
        password: String,
        #[arg(help = "Encryption mode: encrypted or plain")]
        encryption: String,
    },
    Unlock {
        #[arg(help = "Vault password")]
        password: String,
    },
    ChangePassword {
        #[arg(help = "Current password")]
        current: String,
        #[arg(help = "New password")]
        new: String,
    },
    RotateKey {
        #[arg(help = "Vault password")]
        password: String,
    },
}

#[derive(clap::Subcommand, Debug)]
pub(crate) enum RecoveryAction {
    Status,
    Unlock {
        #[arg(help = "Recovery key")]
        recovery_key: String,
        #[arg(help = "New vault password")]
        new_password: String,
    },
    Regenerate {
        #[arg(help = "Vault password")]
        password: String,
    },
    Confirm,
    Acknowledge,
}

#[derive(clap::Subcommand, Debug)]
pub(crate) enum SessionAction {
    State,
}

#[derive(clap::Subcommand, Debug)]
pub(crate) enum FolderAction {
    List {
        #[arg(help = "Folder name or path (e.g. Docs/Sub; defaults to listing the root folder)")]
        name: Option<String>,
    },
    Create {
        #[arg(help = "Folder name")]
        name: String,
        #[arg(help = "Parent folder path (e.g. Docs/Sub; defaults to root)")]
        parent: Option<String>,
    },
}

#[derive(clap::Subcommand, Debug)]
pub(crate) enum FileAction {
    Info {
        #[arg(help = "File name or path (e.g. Docs/notes.txt)")]
        name: String,
    },
    Upload {
        #[arg(help = "Comma-separated local file paths")]
        paths: Vec<String>,
        #[arg(long, help = "Parent folder path (e.g. Docs/Sub; defaults to root)")]
        parent: Option<String>,
        #[arg(short, long, help = "Return immediately after submission and print the request id")]
        detach: bool,
    },
    Download {
        #[arg(help = "File name or path (e.g. Docs/notes.txt)")]
        name: String,
        #[arg(help = "Destination path")]
        destination: String,
        #[arg(long, help = "Overwrite the destination if it already exists")]
        force: bool,
        #[arg(short, long, help = "Return immediately after submission and print the request id")]
        detach: bool,
    },
}

#[derive(clap::Subcommand, Debug)]
pub(crate) enum NodeAction {
    Rename {
        #[arg(help = "Node name or path (e.g. Docs/notes.txt)")]
        name: String,
        #[arg(help = "New name")]
        new_name: String,
        #[arg(short, long, help = "Return immediately after submission and print the request id")]
        detach: bool,
    },
    Move {
        #[arg(help = "Node name or path (e.g. Docs/notes.txt)")]
        name: String,
        #[arg(help = "New parent folder path (e.g. Docs/Sub)")]
        new_parent: String,
        #[arg(short, long, help = "Return immediately after submission and print the request id")]
        detach: bool,
    },
    Delete {
        #[arg(help = "Node name or path (e.g. Docs/notes.txt)")]
        name: String,
        #[arg(short, long, help = "Return immediately after submission and print the request id")]
        detach: bool,
    },
    Resolve {
        #[arg(help = "Path segments, e.g. Photos notes.txt")]
        path: Vec<String>,
    },
    Search {
        #[arg(help = "Search text")]
        text: String,
        #[arg(short, long, help = "Maximum number of results")]
        limit: Option<u32>,
    },
}

#[derive(clap::Subcommand, Debug)]
pub(crate) enum SettingsAction {
    Show,
    SetEncryption {
        #[arg(help = "Encryption mode: encrypted or plain")]
        mode: String,
    },
}

#[derive(clap::Subcommand, Debug)]
pub(crate) enum StorageAction {
    Stats,
}

#[derive(clap::Subcommand, Debug)]
pub(crate) enum OperationAction {
    List,
    Cancel {
        #[arg(help = "Target request UUID")]
        target_request_id: String,
    },
}

fn parse_journal_kind(value: &str) -> Result<JournalKind, String> {
    match value {
        "vault_apply" => Ok(JournalKind::VaultApply),
        "rebuild" => Ok(JournalKind::Rebuild),
        "upload" => Ok(JournalKind::Upload),
        "delete" => Ok(JournalKind::Delete),
        "migration" => Ok(JournalKind::Migration),
        "password_change" => Ok(JournalKind::PasswordChange),
        "vault_key_rotation" => Ok(JournalKind::VaultKeyRotation),
        "recovery_set_replacement" => Ok(JournalKind::RecoverySetReplacement),
        "master_account_move" => Ok(JournalKind::MasterAccountMove),
        other => Err(format!("unknown journal kind '{other}'")),
    }
}

fn parse_journal_state(value: &str) -> Result<JournalState, String> {
    match value {
        "pending" => Ok(JournalState::Pending),
        "applied" => Ok(JournalState::Applied),
        "failed" => Ok(JournalState::Failed),
        other => Err(format!("unknown journal state '{other}'")),
    }
}

fn parse_log_level(value: &str) -> Result<LogLevel, String> {
    LogLevel::parse(value).ok_or_else(|| format!("unknown log level '{value}'"))
}

#[cfg(test)]
mod tests;
