use std::path::Path;
use std::time::Duration;

use ipc::{Client, IpcdError};
use protocol::{CoreHandle, QueryResult, SessionState};

use super::{Cli, Commands};
use crate::backend;
use crate::cli::{
    AccountAction, FileAction, FolderAction, NodeAction, OperationAction, RecoveryAction,
    SessionAction, SettingsAction, StorageAction, VaultAction,
};

mod accounts;
mod acknowledge_recovery_keys;
mod cancel_operation;
mod change_password;
mod confirm_recovery_keys;
mod connect_account;
mod create_folder;
mod create_vault;
mod delete;
mod disconnect_account;
mod download_file;
mod file;
mod folder;
mod interrupt;
mod journal;
mod logs;
mod move_cmd;
mod operations;
mod recovery_status;
mod regenerate_recovery_keys;
mod remove_account;
mod rename;
mod resolve;
mod rotate_vault_key;
mod runner;
mod search;
mod session_state;
mod set_encryption_default;
mod settings;
mod storage_stats;
mod unlock_vault;
mod unlock_with_recovery_key;
mod upload_files;

use accounts::handle as handle_accounts;
use acknowledge_recovery_keys::handle as handle_acknowledge_recovery_keys;
use cancel_operation::handle as handle_cancel_operation;
use change_password::handle as handle_change_password;
use confirm_recovery_keys::handle as handle_confirm_recovery_keys;
use connect_account::handle as handle_connect_account;
use create_folder::handle as handle_create_folder;
use create_vault::handle as handle_create_vault;
use delete::handle as handle_delete;
use disconnect_account::handle as handle_disconnect_account;
use download_file::handle as handle_download_file;
use file::handle as handle_file;
use folder::handle as handle_folder;
use journal::handle as handle_journal;
use logs::handle as handle_logs;
use move_cmd::handle as handle_move;
use operations::handle as handle_operations;
use recovery_status::handle as handle_recovery_status;
use regenerate_recovery_keys::handle as handle_regenerate_recovery_keys;
use remove_account::handle as handle_remove_account;
use rename::handle as handle_rename;
use resolve::handle_resolve_path;
use rotate_vault_key::handle as handle_rotate_vault_key;
use search::handle as handle_search;
use session_state::handle as handle_session_state;
use set_encryption_default::handle as handle_set_encryption_default;
use settings::handle as handle_settings;
use storage_stats::handle as handle_storage_stats;
use unlock_vault::handle as handle_unlock_vault;
use unlock_with_recovery_key::handle as handle_unlock_with_recovery_key;
use upload_files::handle as handle_upload_files;

pub struct DaemonSession {
    runtime: tokio::runtime::Runtime,
    client: Client,
}

impl DaemonSession {
    pub fn core(&self) -> &CoreHandle {
        self.client.handle()
    }

    pub fn close(self) {
        let Self { runtime, client } = self;
        runtime.block_on(client.close());
    }
}

pub fn run_cli(cli: Cli) -> Result<(), String> {
    let socket = cli.daemon_socket();
    let session = connect_daemon(&socket)?;

    let result = match cli.command {
        Some(command) => run_subcommand(session.core(), command),
        None => Ok(()),
    };
    session.close();
    result
}

pub(crate) fn connect_daemon(socket: &Path) -> Result<DaemonSession, String> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("failed to start async runtime: {e}"))?;
    let client = runtime
        .block_on(Client::connect(socket))
        .map_err(|err| daemon_connect_error_message(socket, &err))?;
    Ok(DaemonSession { runtime, client })
}

pub(crate) fn daemon_connect_error_message(socket: &Path, err: &IpcdError) -> String {
    let detail = err.client_message();
    let display = socket.display();
    if matches!(err, IpcdError::Io(_) | IpcdError::WebSocket(_)) {
        return format!(
            "could not connect to daemon at {display} ({detail})\n\
             Start unifsd or set --socket to the daemon socket path."
        );
    }
    format!("daemon at {display}: {detail}")
}

fn run_subcommand(core: &CoreHandle, command: Commands) -> Result<(), String> {
    match command {
        Commands::Account { action } => match action {
            AccountAction::List => handle_accounts(core),
            AccountAction::Connect { provider } => handle_connect_account(core, &provider),
            AccountAction::Disconnect { identifier } => {
                handle_disconnect_account(core, &identifier)
            }
            AccountAction::Remove { identifier } => handle_remove_account(core, &identifier),
        },
        Commands::Vault { action } => match action {
            VaultAction::Create { password, encryption } => {
                handle_create_vault(core, &password, &encryption)
            }
            VaultAction::Unlock { password } => handle_unlock_vault(core, &password),
            VaultAction::ChangePassword { current, new } => {
                handle_change_password(core, &current, &new)
            }
            VaultAction::RotateKey { password } => handle_rotate_vault_key(core, &password),
        },
        Commands::Recovery { action } => match action {
            RecoveryAction::Status => handle_recovery_status(core),
            RecoveryAction::Unlock { recovery_key, new_password } => {
                handle_unlock_with_recovery_key(core, &recovery_key, &new_password)
            }
            RecoveryAction::Regenerate { password } => {
                handle_regenerate_recovery_keys(core, &password)
            }
            RecoveryAction::Confirm => handle_confirm_recovery_keys(core),
            RecoveryAction::Acknowledge => handle_acknowledge_recovery_keys(core),
        },
        Commands::Session { action } => match action {
            SessionAction::State => handle_session_state(core),
        },
        Commands::Folder { action } => match action {
            FolderAction::List { name } => handle_folder(core, name.as_deref()),
            FolderAction::Create { parent, name } => {
                handle_create_folder(core, parent.as_deref(), &name)
            }
        },
        Commands::File { action } => match action {
            FileAction::Info { name } => handle_file(core, &name),
            FileAction::Upload { parent, paths, detach } => {
                handle_upload_files(core, parent.as_deref(), &paths, detach)
            }
            FileAction::Download { name, destination, force, detach } => {
                handle_download_file(core, &name, &destination, force, detach)
            }
        },
        Commands::Node { action } => match action {
            NodeAction::Rename { name, new_name, detach } => {
                handle_rename(core, &name, &new_name, detach)
            }
            NodeAction::Move { name, new_parent, detach } => {
                handle_move(core, &name, &new_parent, detach)
            }
            NodeAction::Delete { name, detach } => handle_delete(core, &name, detach),
            NodeAction::Resolve { path } => handle_resolve_path(core, path),
            NodeAction::Search { text, limit } => handle_search(core, &text, limit),
        },
        Commands::Settings { action } => match action {
            SettingsAction::Show => handle_settings(core),
            SettingsAction::SetEncryption { mode } => handle_set_encryption_default(core, &mode),
        },
        Commands::Storage { action } => match action {
            StorageAction::Stats => handle_storage_stats(core),
        },
        Commands::Operation { action } => match action {
            OperationAction::List => handle_operations(core),
            OperationAction::Cancel { target_request_id } => {
                handle_cancel_operation(core, &target_request_id)
            }
        },
        Commands::Journal { limit, kind, state } => handle_journal(core, limit, kind, state),
        Commands::Logs { limit, level, grep } => handle_logs(core, limit, level, grep),
        Commands::Completions { .. } => unreachable!("completions handled in main"),
    }
}

pub(crate) fn require_unlocked_vault(core: &CoreHandle) -> Result<(), String> {
    let handle = backend::query_session_state(core).map_err(|e| e.to_string())?;
    let result =
        backend::wait_for_query_result(&handle, Duration::from_secs(10)).map_err(|failure| {
            failure.describe(
                "could not check vault state: session state query timed out.\n\
             Make sure an account is connected and the vault is unlocked:\n\
              unifs-cli account connect local\n\
              unifs-cli vault create <password> encrypted\n\
              unifs-cli vault unlock <password>",
            )
        })?;
    match result {
        QueryResult::SessionState(report) => match report.state {
            SessionState::Unlocked => Ok(()),
            SessionState::Locked => {
                Err("the vault is locked. Unlock it first:\n  unifs-cli vault unlock <password>"
                    .to_owned())
            }
            SessionState::NoVault => Err(
                "no local vault state. If your vault already exists in the cloud, unlock it first:\n  \
                 unifs-cli vault unlock <password>\n\
                 Otherwise connect an account and create one:\n  \
                 unifs-cli account connect <provider>\n  \
                 unifs-cli vault create <password> encrypted"
                    .to_owned(),
            ),
        },
        _ => Err("unexpected result while checking vault state".to_owned()),
    }
}

#[cfg(test)]
mod daemon_ipc_tests;

#[cfg(test)]
mod tests;

pub(crate) fn print_recovery_keys(keys: &protocol::RecoveryKeySet) {
    println!("recovery keys (store them somewhere safe):");
    for key in keys.keys() {
        println!("  {}", key.expose_secret());
    }
}
