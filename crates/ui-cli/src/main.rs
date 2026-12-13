#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use std::process::ExitCode;

use clap::Parser;

mod backend;
mod commands;
mod completions;

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(err) => err.exit(),
    };

    // Shell completions don't need the app core; handle them before building it.
    if let Some(Commands::Completions { shell }) = &cli.command {
        completions::generate(shell);
        return ExitCode::from(0);
    }

    // Require a subcommand; running with no subcommand is a no-op.
    if cli.command.is_none() {
        eprintln!("unifs: no subcommand provided. Run 'unifs-cli --help' for usage.");
        return ExitCode::from(2);
    }

    match commands::run_cli(cli) {
        Ok(()) => ExitCode::from(0),
        Err(error) => {
            eprintln!("unifs: {error}");
            ExitCode::from(1)
        }
    }
}

#[derive(Parser, Debug)]
#[command(name = "unifs-cli", about = "Command-line interface for Unifs.", version = env!("CARGO_PKG_VERSION"))]
struct Cli {
    #[arg(short, long, global = true, help = "Path to config.toml")]
    config: Option<std::path::PathBuf>,

    #[arg(short, long, global = true, help = "Path to the data directory")]
    data_dir: Option<std::path::PathBuf>,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(clap::Subcommand, Debug)]
enum Commands {
    /// Query the current vault/session state.
    SessionState,
    /// List connected accounts.
    Accounts,
    /// List the contents of a folder. Omits the name to list the root folder.
    Folder {
        #[arg(help = "Folder name (defaults to listing the root folder)")]
        name: Option<String>,
    },
    /// Get file details.
    File {
        #[arg(help = "File name")]
        name: String,
    },
    /// Search for files matching text.
    Search {
        #[arg(help = "Search text")]
        text: String,
        #[arg(short, long, help = "Maximum number of results")]
        limit: Option<u32>,
    },
    /// Get storage statistics.
    StorageStats,
    /// List in-progress and completed operations.
    Operations,
    /// Get recovery key status.
    RecoveryStatus,
    /// Get current settings.
    Settings,
    /// Connect an account.
    ConnectAccount {
        #[arg(help = "Provider: local or gdrive")]
        provider: String,
    },
    /// Disconnect an account.
    DisconnectAccount {
        #[arg(help = "Account display identifier")]
        identifier: String,
    },
    /// Remove an account.
    RemoveAccount {
        #[arg(help = "Account display identifier")]
        identifier: String,
    },
    /// Create a vault.
    CreateVault {
        #[arg(help = "Vault password")]
        password: String,
        #[arg(help = "Encryption mode: encrypted or plain")]
        encryption: String,
    },
    /// Unlock a vault.
    UnlockVault {
        #[arg(help = "Vault password")]
        password: String,
    },
    /// Change the vault password.
    ChangePassword {
        #[arg(help = "Current password")]
        current: String,
        #[arg(help = "New password")]
        new: String,
    },
    /// Set the default encryption mode.
    SetEncryptionDefault {
        #[arg(help = "Encryption mode: encrypted or plain")]
        mode: String,
    },
    /// Upload files to a folder.
    UploadFiles {
        #[arg(help = "Comma-separated local file paths")]
        paths: Vec<String>,
        #[arg(long, help = "Parent folder name (defaults to root)")]
        parent: Option<String>,
    },
    /// Download a file to a destination.
    DownloadFile {
        #[arg(help = "File name")]
        name: String,
        #[arg(help = "Destination path")]
        destination: String,
    },
    /// Create a folder.
    CreateFolder {
        #[arg(help = "Folder name")]
        name: String,
        #[arg(help = "Parent folder name (defaults to root)")]
        parent: Option<String>,
    },
    /// Rename a node.
    Rename {
        #[arg(help = "Node name")]
        name: String,
        #[arg(help = "New name")]
        new_name: String,
    },
    /// Move a node to a new parent folder.
    Move {
        #[arg(help = "Node name")]
        name: String,
        #[arg(help = "New parent folder name")]
        new_parent: String,
    },
    /// Resolve a path like ["Photos", "notes.txt"] to a node ID.
    ResolvePath {
        #[arg(help = "Path segments, e.g. Photos notes.txt")]
        path: Vec<String>,
    },
    /// Delete a node.
    Delete {
        #[arg(help = "Node name")]
        name: String,
    },
    /// Cancel an in-progress operation.
    CancelOperation {
        #[arg(help = "Target request UUID")]
        target_request_id: String,
    },
    /// Generate shell completions.
    Completions {
        #[arg(help = "Shell: bash, zsh, fish, powershell")]
        shell: String,
    },
}
