use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(feature = "local-provider")]
use std::sync::Arc;

#[cfg(feature = "local-provider")]
use app::load_config_from;
use app::{load_config, AppError, LoadedConfig, UnifsApp, UnifsAppBuilder};
#[cfg(feature = "local-provider")]
use app::{sleep_ms, SystemClock, SystemRng};
use ipc::{Client, IpcdError};
use protocol::{CoreHandle, QueryResult, SessionState};

use super::Cli;
use crate::backend;

mod accounts;
mod cancel_operation;
mod change_password;
mod connect_account;
mod create_folder;
mod create_vault;
mod delete;
mod disconnect_account;
mod download_file;
mod file;
mod folder;
mod move_cmd;
mod operations;
mod recovery_status;
mod remove_account;
mod rename;
mod resolve;
mod search;
mod session_state;
mod set_encryption_default;
mod settings;
mod storage_stats;
mod unlock_vault;
mod upload_files;

use accounts::handle as handle_accounts;
use cancel_operation::handle as handle_cancel_operation;
use change_password::handle as handle_change_password;
use connect_account::handle as handle_connect_account;
use create_folder::handle as handle_create_folder;
use create_vault::handle as handle_create_vault;
use delete::handle as handle_delete;
use disconnect_account::handle as handle_disconnect_account;
use download_file::handle as handle_download_file;
use file::handle as handle_file;
use folder::handle as handle_folder;
use move_cmd::handle as handle_move;
use operations::handle as handle_operations;
use recovery_status::handle as handle_recovery_status;
use remove_account::handle as handle_remove_account;
use rename::handle as handle_rename;
use resolve::handle_resolve_path;
use search::handle as handle_search;
use session_state::handle as handle_session_state;
use set_encryption_default::handle as handle_set_encryption_default;
use settings::handle as handle_settings;
use storage_stats::handle as handle_storage_stats;
use unlock_vault::handle as handle_unlock_vault;
use upload_files::handle as handle_upload_files;

#[cfg(feature = "local-provider")]
#[allow(dead_code)]
pub(crate) mod local {
    use super::*;
    use provider_api::{Clock, ProviderFactory, ProviderFuture, QuotaState};
    use provider_local::{build_dev_factory_with_reporter, PersistReporter, Sleeper};

    pub(crate) const LOCAL_ALIGNMENT: u64 = 262_144;
    pub(crate) const LOCAL_TOTAL_BYTES: u64 = 10 * 1024 * 1024 * 1024;
    pub(crate) const LOCAL_AUTHORIZE_DELAY_MS: u64 = 0;
    pub(crate) const LOCAL_ROOT_NAME: &str = "local-provider";

    pub(crate) struct AppSleeper;

    impl Sleeper for AppSleeper {
        fn sleep(&self, millis: u64) -> ProviderFuture<'static, ()> {
            Box::pin(async move {
                sleep_ms(millis).await;
                Ok(())
            })
        }
    }

    pub(crate) struct TracingReporter;

    impl PersistReporter for TracingReporter {
        fn report(&self, message: &str) {
            tracing::warn!(detail = message, "local provider state problem");
        }
    }

    #[allow(dead_code)]
    pub(crate) fn local_provider_root(data: &Path) -> Result<PathBuf, AppError> {
        Ok(data.join(LOCAL_ROOT_NAME))
    }

    pub(crate) fn build_core_local(data_dir: PathBuf) -> Result<UnifsApp, AppError> {
        let loaded = load_config_from(Path::new("/nonexistent-un-cli-test.toml"));
        let paths = prepare_data_dir(&data_dir)?;
        let mut builder = UnifsAppBuilder::new()
            .with_config(loaded.config)
            .with_database_path(Some(paths.database))
            .with_cache_dir(paths.cache)
            .with_local_database(true);

        let root = local_provider_root(&data_dir)?;
        let factory = build_dev_factory_with_reporter(
            Arc::new(SystemClock) as Arc<dyn Clock>,
            LOCAL_ALIGNMENT,
            true,
            QuotaState::Finite { total_bytes: LOCAL_TOTAL_BYTES, used_bytes: 0 },
            root,
            LOCAL_AUTHORIZE_DELAY_MS,
            Arc::new(AppSleeper),
            Box::new(SystemRng),
            Arc::new(TracingReporter),
        )?;
        builder = builder.with_provider_factory(Arc::new(factory) as Arc<dyn ProviderFactory>);

        builder.build()
    }
}

pub fn run_cli(cli: Cli) -> Result<(), String> {
    let _ = (&cli.config, &cli.data_dir);
    let addr = parse_daemon_socket_addr(cli.daemon_listen_addr())?;
    let token = cli.resolved_daemon_token();
    let token_ref = token.as_deref();
    let core = connect_daemon(addr, token_ref)?;

    if let Some(command) = cli.command {
        run_subcommand(&core, command)?;
    }

    Ok(())
}

pub(crate) fn parse_daemon_socket_addr(addr: &str) -> Result<SocketAddr, String> {
    addr.parse().map_err(|_| format!("invalid daemon address `{addr}` (expected HOST:PORT)"))
}

pub(crate) fn connect_daemon(addr: SocketAddr, token: Option<&str>) -> Result<CoreHandle, String> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("failed to start async runtime: {e}"))?;
    runtime
        .block_on(Client::connect(addr, token))
        .map(|client| client.into_handle())
        .map_err(|err| daemon_connect_error_message(addr, &err))
}

pub(crate) fn daemon_connect_error_message(addr: SocketAddr, err: &IpcdError) -> String {
    let detail = err.client_message();
    if matches!(err, IpcdError::Protocol(msg) if msg.contains("authentication failed")) {
        return format!(
            "daemon at {addr} rejected authentication ({detail})\n\
             Check --daemon-token or UNIFS_DAEMON_TOKEN matches the running unifsd token."
        );
    }
    if matches!(err, IpcdError::Io(_) | IpcdError::WebSocket(_) | IpcdError::Tls(_)) {
        return format!(
            "could not connect to daemon at {addr} ({detail})\n\
             Start unifsd or set --daemon-addr to the daemon listen address."
        );
    }
    format!("daemon at {addr}: {detail}")
}

fn run_subcommand(core: &CoreHandle, command: Commands) -> Result<(), String> {
    match command {
        Commands::SessionState => handle_session_state(core),
        Commands::Accounts => handle_accounts(core),
        Commands::Folder { name } => handle_folder(core, name.as_deref()),
        Commands::File { name } => handle_file(core, &name),
        Commands::Search { text, limit } => handle_search(core, &text, limit),
        Commands::StorageStats => handle_storage_stats(core),
        Commands::Operations => handle_operations(core),
        Commands::RecoveryStatus => handle_recovery_status(core),
        Commands::Settings => handle_settings(core),
        Commands::ConnectAccount { provider } => handle_connect_account(core, &provider),
        Commands::DisconnectAccount { identifier } => handle_disconnect_account(core, &identifier),
        Commands::RemoveAccount { identifier } => handle_remove_account(core, &identifier),
        Commands::CreateVault { password, encryption } => {
            handle_create_vault(core, &password, &encryption)
        }
        Commands::UnlockVault { password } => handle_unlock_vault(core, &password),
        Commands::ChangePassword { current, new } => handle_change_password(core, &current, &new),
        Commands::SetEncryptionDefault { mode } => handle_set_encryption_default(core, &mode),
        Commands::UploadFiles { parent, paths } => {
            handle_upload_files(core, parent.as_deref(), &paths)
        }
        Commands::DownloadFile { name, destination } => {
            handle_download_file(core, &name, &destination)
        }
        Commands::CreateFolder { parent, name } => {
            handle_create_folder(core, parent.as_deref(), &name)
        }
        Commands::Rename { name, new_name } => handle_rename(core, &name, &new_name),
        Commands::Move { name, new_parent } => handle_move(core, &name, &new_parent),
        Commands::ResolvePath { path } => handle_resolve_path(core, path),
        Commands::Delete { name } => handle_delete(core, &name),
        Commands::CancelOperation { target_request_id } => {
            handle_cancel_operation(core, &target_request_id)
        }
        Commands::Completions { .. } => unreachable!("completions handled in main"),
    }
}

pub(crate) fn require_unlocked_vault(core: &CoreHandle) -> Result<(), String> {
    let handle = backend::query_session_state(core).map_err(|e| e.code().to_owned())?;
    let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10)) else {
        return Err("could not check vault state: session-state query timed out.\n\
             Make sure an account is connected and the vault is unlocked:\n\
              unifs-cli connect-account local\n\
              unifs-cli create-vault <password> encrypted\n\
              unifs-cli unlock-vault <password>"
            .to_owned());
    };
    match result {
        QueryResult::SessionState(report) => match report.state {
            SessionState::Unlocked => Ok(()),
            SessionState::Locked => {
                Err("the vault is locked. Unlock it first:\n  unifs-cli unlock-vault <password>"
                    .to_owned())
            }
            SessionState::NoVault => Err("no vault exists. Create and unlock one first:\n\
                  unifs-cli create-vault <password> encrypted\n\
                  unifs-cli unlock-vault <password>"
                .to_owned()),
        },
        _ => Err("unexpected result while checking vault state".to_owned()),
    }
}

pub fn build_core_from(loaded: LoadedConfig, data_dir: PathBuf) -> Result<UnifsApp, AppError> {
    let paths = prepare_data_dir(&data_dir)?;
    let mut builder = UnifsAppBuilder::new()
        .with_config(loaded.config)
        .with_database_path(Some(paths.database))
        .with_cache_dir(paths.cache);

    #[cfg(feature = "local-provider")]
    {
        use local::{AppSleeper, TracingReporter};
        use provider_api::{Clock, ProviderFactory, QuotaState};
        use provider_local::build_dev_factory_with_reporter;
        use std::sync::Arc;

        let root = data_dir.join(local::LOCAL_ROOT_NAME);
        let factory = build_dev_factory_with_reporter(
            Arc::new(SystemClock) as Arc<dyn Clock>,
            local::LOCAL_ALIGNMENT,
            true,
            QuotaState::Finite { total_bytes: local::LOCAL_TOTAL_BYTES, used_bytes: 0 },
            root,
            local::LOCAL_AUTHORIZE_DELAY_MS,
            Arc::new(AppSleeper),
            Box::new(SystemRng),
            Arc::new(TracingReporter),
        )?;
        builder = builder.with_provider_factory(Arc::new(factory) as Arc<dyn ProviderFactory>);
        builder = builder.with_local_database(true);
    }

    if let Some(drive) = loaded.gdrive {
        builder = builder.with_gdrive(drive);
    } else {
        tracing::warn!(
            path = %data_dir.display(),
            "Google Drive is not configured; set gdrive.client_id and gdrive.client_secret"
        );
    }

    builder.build()
}

#[allow(dead_code)]
pub fn build_core() -> Result<CoreHandle, AppError> {
    let loaded = load_config();
    let data = data_dir();
    let app = build_core_from(loaded, data)?;
    Ok(app.handle())
}

fn data_dir() -> PathBuf {
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|value| !value.as_os_str().is_empty())
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
            })
            .unwrap_or_else(|| std::env::temp_dir().join("unifs"))
            .join("unifs")
    }
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(|home| PathBuf::from(home).join("Library/Application Support"))
            })
            .unwrap_or_else(|| std::env::temp_dir().join("Unifs"))
            .join("Unifs")
    }
}

fn prepare_data_dir(dir: &Path) -> Result<DataPaths, AppError> {
    std::fs::create_dir_all(dir).map_err(|_| AppError::PersistenceUnavailable)?;
    Ok(DataPaths { database: dir.join("unifs.sqlite"), cache: dir.join("cache") })
}

#[derive(Debug)]
struct DataPaths {
    database: PathBuf,
    cache: PathBuf,
}

use crate::Commands;

#[cfg(test)]
mod daemon_ipc_tests {
    use super::*;
    use std::io;

    #[test]
    fn parse_daemon_socket_addr_accepts_host_port() {
        let addr = parse_daemon_socket_addr("127.0.0.1:8765").expect("parse");
        assert_eq!(addr, "127.0.0.1:8765".parse().expect("socket"));
    }

    #[test]
    fn parse_daemon_socket_addr_rejects_garbage() {
        let err = parse_daemon_socket_addr("not-an-address").expect_err("parse");
        assert!(err.contains("invalid daemon address"));
        assert!(err.contains("HOST:PORT"));
    }

    #[test]
    fn daemon_connect_error_message_maps_auth_failure() {
        let addr: SocketAddr = "127.0.0.1:8765".parse().expect("addr");
        let err = IpcdError::Protocol("authentication failed: invalid token".to_owned());
        let msg = daemon_connect_error_message(addr, &err);
        assert!(msg.contains("127.0.0.1:8765"));
        assert!(msg.contains("UNIFS_DAEMON_TOKEN"));
    }

    #[test]
    fn daemon_connect_error_message_maps_connection_failure() {
        let addr: SocketAddr = "127.0.0.1:8765".parse().expect("addr");
        let err = IpcdError::Io(io::Error::new(io::ErrorKind::ConnectionRefused, "refused"));
        let msg = daemon_connect_error_message(addr, &err);
        assert!(msg.contains("could not connect"));
        assert!(msg.contains("unifsd"));
    }
}

#[cfg(all(test, feature = "local-provider"))]
mod tests;
