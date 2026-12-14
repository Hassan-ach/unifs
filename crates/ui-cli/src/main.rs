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

    if let Some(Commands::Completions { shell }) = &cli.command {
        completions::generate(shell);
        return ExitCode::from(0);
    }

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

pub(crate) const DEFAULT_DAEMON_ADDR: &str = "127.0.0.1:8765";

#[derive(Parser, Debug)]
#[command(name = "unifs-cli", about = "Command-line interface for Unifs.", version = env!("CARGO_PKG_VERSION"))]
struct Cli {
    #[arg(short, long, global = true, help = "Path to config.toml")]
    config: Option<std::path::PathBuf>,

    #[arg(short, long, global = true, help = "Path to the data directory")]
    data_dir: Option<std::path::PathBuf>,

    #[arg(
        long,
        global = true,
        default_value = DEFAULT_DAEMON_ADDR,
        help = "Daemon listen address"
    )]
    daemon_addr: String,

    #[arg(long, global = true, help = "Daemon auth token")]
    daemon_token: Option<String>,

    #[command(subcommand)]
    command: Option<Commands>,
}

pub(crate) fn resolve_daemon_token(
    flag: &Option<String>,
    read_env: impl FnOnce() -> Option<String>,
) -> Option<String> {
    flag.clone().or_else(read_env)
}

impl Cli {
    pub(crate) fn daemon_listen_addr(&self) -> &str {
        &self.daemon_addr
    }

    pub(crate) fn resolved_daemon_token(&self) -> Option<String> {
        resolve_daemon_token(&self.daemon_token, || std::env::var("UNIFS_DAEMON_TOKEN").ok())
    }
}

#[cfg(test)]
mod daemon_connection_tests {
    use super::*;

    #[test]
    fn default_daemon_addr() {
        let cli =
            Cli::try_parse_from(["unifs-cli", "session-state"]).expect("parse session-state");
        assert_eq!(cli.daemon_listen_addr(), DEFAULT_DAEMON_ADDR);
        assert!(cli.resolved_daemon_token().is_none());
    }

    #[test]
    fn explicit_daemon_addr_flag() {
        let cli = Cli::try_parse_from([
            "unifs-cli",
            "--daemon-addr",
            "10.0.0.2:9999",
            "session-state",
        ])
        .expect("parse");
        assert_eq!(cli.daemon_listen_addr(), "10.0.0.2:9999");
    }

    #[test]
    fn explicit_daemon_token_flag() {
        let cli = Cli::try_parse_from([
            "unifs-cli",
            "--daemon-token",
            "secret-flag",
            "session-state",
        ])
        .expect("parse");
        assert_eq!(cli.resolved_daemon_token().as_deref(), Some("secret-flag"));
    }

    #[test]
    fn daemon_token_from_env_when_flag_missing() {
        let token = resolve_daemon_token(&None, || Some("secret-env".into()));
        assert_eq!(token.as_deref(), Some("secret-env"));
        let cli = Cli::try_parse_from(["unifs-cli", "session-state"]).expect("parse");
        assert!(cli.daemon_token.is_none());
        let token = resolve_daemon_token(&cli.daemon_token, || Some("secret-env".into()));
        assert_eq!(token.as_deref(), Some("secret-env"));
    }

    #[test]
    fn daemon_token_flag_takes_precedence_over_env() {
        let cli = Cli::try_parse_from([
            "unifs-cli",
            "--daemon-token",
            "from-flag",
            "session-state",
        ])
        .expect("parse");
        let token =
            resolve_daemon_token(&cli.daemon_token, || Some("from-env".into()));
        assert_eq!(token.as_deref(), Some("from-flag"));
    }

    #[test]
    fn existing_global_flags_and_subcommand_still_parse() {
        let cli = Cli::try_parse_from([
            "unifs-cli",
            "-c",
            "/tmp/unifs.toml",
            "--data-dir",
            "/tmp/unifs-data",
            "accounts",
        ])
        .expect("parse");
        assert_eq!(cli.config.as_deref(), Some(std::path::Path::new("/tmp/unifs.toml")));
        assert_eq!(cli.data_dir.as_deref(), Some(std::path::Path::new("/tmp/unifs-data")));
        assert!(matches!(cli.command, Some(Commands::Accounts)));
    }
}

#[derive(clap::Subcommand, Debug)]
enum Commands {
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
        #[arg(help = "Shell: bash, zsh, fish, powershell")]
        shell: String,
    },
}
