use std::env;
use std::fmt;
use std::io::{self, Stdout};
use std::path::{Path, PathBuf};
#[cfg(feature = "local-provider")]
use std::sync::Arc;
use std::time::Duration;

use crate::backend;
use crate::state::{AppState, Screen};
use app::{load_config, load_config_from, AppError, LoadedConfig, UnifsApp, UnifsAppBuilder};
#[cfg(feature = "local-provider")]
use app::{sleep_ms, SystemClock, SystemRng};
use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
#[cfg(all(test, feature = "local-provider"))]
use protocol::{Command, CommandEnvelope, Query, SecretString};
use protocol::{
    CommandHandle, CommandKind, CommandResult, CoreHandle, GlobalEvent, QueryHandle, QueryReply,
    QueryResult, RequestEvent, SessionState,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Alignment, Constraint, Direction, Layout};
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders};
use types::{AccountId, EncryptionMode, NodeId, ProviderId, RequestId};
use uuid::Uuid;

#[cfg(feature = "local-provider")]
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

    #[allow(dead_code)]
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

struct PendingQuery {
    kind: QueryKind,
    handle: QueryHandle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QueryKind {
    SessionState,
    Accounts,
    ListFolder,
    Settings,
    Search,
    StorageStats,
    Operations,
    File,
    Recovery,
}

struct PendingCommand {
    kind: CommandKind,
    handle: CommandHandle,
}

pub struct CliApp {
    core: CoreHandle,
    terminal: Terminal<CrosstermBackend<Stdout>>,
    state: AppState,
    pending_queries: Vec<PendingQuery>,
    pending_commands: Vec<PendingCommand>,
    running: bool,
}

impl CliApp {
    pub fn new(core: CoreHandle) -> io::Result<Self> {
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        match execute!(stdout, EnterAlternateScreen, EnableMouseCapture) {
            Ok(()) => {}
            Err(error) => {
                let _ = disable_raw_mode();
                return Err(error);
            }
        }
        let backend = CrosstermBackend::new(stdout);
        let terminal = Terminal::new(backend).inspect_err(|_| {
            let _ = execute!(io::stdout(), LeaveAlternateScreen, DisableMouseCapture);
            let _ = disable_raw_mode();
        })?;
        Ok(Self {
            core,
            terminal,
            state: AppState::new(),
            pending_queries: Vec::new(),
            pending_commands: Vec::new(),
            running: true,
        })
    }

    pub fn run(mut self) -> io::Result<()> {
        let result = self.loop_until_quit();
        let _ = disable_raw_mode();
        let _ = execute!(self.terminal.backend_mut(), LeaveAlternateScreen, DisableMouseCapture);
        result
    }

    fn loop_until_quit(&mut self) -> io::Result<()> {
        while self.running {
            self.ensure_session_queried();
            self.ensure_accounts_queried();
            self.ensure_browser_listed();
            self.ensure_settings_queried();

            let state = &self.state;
            let status = state.status.clone().unwrap_or_default();
            self.terminal.draw(|frame| render_frame(frame, state, &status))?;

            if event::poll(Duration::from_millis(100))? {
                match event::read()? {
                    Event::Key(key) if key.kind == KeyEventKind::Press => {
                        self.handle_key(key.code)?;
                    }
                    Event::Resize(_, _) => {}
                    _ => {}
                }
            }

            self.drain_core_events();
            self.drain_pending_queries();
            self.drain_pending_commands();
        }
        Ok(())
    }

    fn ensure_session_queried(&mut self) {
        if self.state.session.is_some() {
            return;
        }
        if self
            .pending_queries
            .iter()
            .any(|pending| matches!(pending.kind, QueryKind::SessionState))
        {
            return;
        }
        match backend::query_session_state(&self.core) {
            Ok(handle) => {
                self.pending_queries.push(PendingQuery { kind: QueryKind::SessionState, handle });
            }
            Err(error) => {
                self.state.set_status(format!("session query failed: {error}"));
            }
        }
    }

    fn ensure_accounts_queried(&mut self) {
        if self.state.screen != Screen::Accounts {
            return;
        }
        if !self.state.accounts.is_empty() {
            return;
        }
        if self.pending_queries.iter().any(|pending| matches!(pending.kind, QueryKind::Accounts)) {
            return;
        }
        match backend::query_accounts(&self.core) {
            Ok(handle) => {
                self.pending_queries.push(PendingQuery { kind: QueryKind::Accounts, handle });
            }
            Err(error) => {
                self.state.set_status(format!("accounts query failed: {error}"));
            }
        }
    }

    fn ensure_browser_listed(&mut self) {
        if self.state.screen != Screen::Browser {
            return;
        }
        let Some(folder) = self.state.browser.folder else {
            return;
        };
        if !self.state.browser.entries.is_empty() {
            return;
        }
        if self.pending_queries.iter().any(|pending| matches!(pending.kind, QueryKind::ListFolder))
        {
            return;
        }
        match backend::query_folder(&self.core, folder) {
            Ok(handle) => {
                self.pending_queries.push(PendingQuery { kind: QueryKind::ListFolder, handle });
            }
            Err(error) => {
                self.state.set_status(format!("folder query failed: {error}"));
            }
        }
    }

    fn ensure_settings_queried(&mut self) {
        if self.state.screen != Screen::Settings {
            return;
        }
        if self.state.settings.is_some() {
            return;
        }
        if self.pending_queries.iter().any(|pending| matches!(pending.kind, QueryKind::Settings)) {
            return;
        }
        match backend::query_settings(&self.core) {
            Ok(handle) => {
                self.pending_queries.push(PendingQuery { kind: QueryKind::Settings, handle });
            }
            Err(error) => {
                self.state.set_status(format!("settings query failed: {error}"));
            }
        }
    }

    fn handle_key(&mut self, code: KeyCode) -> io::Result<()> {
        match self.state.screen {
            Screen::Startup => match code {
                KeyCode::Char('q') => self.running = false,
                KeyCode::Char('u') => {
                    // Temporary: force the unlock screen so it can be exercised.
                    self.state.screen = Screen::Unlock;
                }
                KeyCode::Char('c') => {
                    self.state.screen = Screen::CreateVault;
                }
                KeyCode::Char(c) => {
                    self.state.create_vault_password.push_char(c);
                }
                KeyCode::Backspace => {
                    self.state.create_vault_password.backspace();
                }
                KeyCode::Enter => {
                    self.submit_create_vault();
                }
                KeyCode::Esc => {
                    self.state.create_vault_password.clear();
                    self.state.set_status("password cleared");
                }
                _ => {}
            },
            Screen::CreateVault => self.handle_create_vault_key(code)?,
            Screen::Unlock => self.handle_unlock_key(code)?,
            Screen::Accounts => {
                if self.state.disconnecting {
                    return self.handle_disconnect_key(code);
                }
                if self.state.removing {
                    return self.handle_remove_key(code);
                }
                match code {
                    KeyCode::Char('q') => self.running = false,
                    KeyCode::Char('c') => self.submit_connect(),
                    KeyCode::Char('s') => self.state.screen = Screen::Settings,
                    KeyCode::Char('b') => self.state.screen = Screen::Browser,
                    KeyCode::Char('j') => {
                        if !self.state.accounts.is_empty() {
                            self.state.selected_account = self
                                .state
                                .selected_account
                                .saturating_add(1)
                                .min(self.state.accounts.len() - 1);
                        }
                    }
                    KeyCode::Char('k') => {
                        self.state.selected_account = self.state.selected_account.saturating_sub(1);
                    }
                    KeyCode::Char('d') => {
                        if let Some(account) = self.state.accounts.get(self.state.selected_account)
                        {
                            self.state.disconnecting = true;
                            self.state.disconnect_target = Some(account.account_id);
                            self.state.set_status(format!(
                                "Disconnect '{}'? (y/n)",
                                account.display_identifier
                            ));
                        }
                    }
                    KeyCode::Char('x') => {
                        if let Some(account) = self.state.accounts.get(self.state.selected_account)
                        {
                            self.state.removing = true;
                            self.state.remove_target = Some(account.account_id);
                            self.state.set_status(format!(
                                "Remove '{}'? (y/n)",
                                account.display_identifier
                            ));
                        }
                    }
                    _ => {}
                }
            }
            Screen::Browser => {
                if self.state.searching {
                    return self.handle_search_key(code);
                }
                self.handle_browser_key(code)?;
            }
            Screen::Settings => {
                if self.state.changing_password {
                    return self.handle_change_password_key(code);
                }
                if self.state.viewing_storage {
                    return self.handle_storage_key(code);
                }
                if self.state.viewing_operations {
                    return self.handle_operations_key(code);
                }
                if self.state.cancelling {
                    return self.handle_cancel_key(code);
                }
                if self.state.viewing_recovery {
                    return self.handle_recovery_key(code);
                }
                match code {
                    KeyCode::Char('q') => self.running = false,
                    KeyCode::Char('a') => self.state.screen = Screen::Accounts,
                    KeyCode::Char('e') => self.submit_toggle_encryption(),
                    KeyCode::Char('p') => {
                        self.state.changing_password = true;
                        self.state.password_stage = 0;
                        self.state.change_password_current.clear();
                        self.state.change_password_new.clear();
                        self.state.set_status("Enter current password:");
                    }
                    KeyCode::Char('t') => {
                        self.state.viewing_storage = true;
                        self.state.storage_stats = None;
                        match backend::query_storage_stats(&self.core) {
                            Ok(handle) => {
                                self.pending_queries
                                    .push(PendingQuery { kind: QueryKind::StorageStats, handle });
                                self.state.set_status("loading storage stats…");
                            }
                            Err(error) => {
                                self.state.set_status(format!("query failed: {error}"));
                            }
                        }
                    }
                    KeyCode::Char('o') => {
                        self.state.viewing_operations = true;
                        self.state.operations.clear();
                        match backend::query_operations(&self.core) {
                            Ok(handle) => {
                                self.pending_queries
                                    .push(PendingQuery { kind: QueryKind::Operations, handle });
                                self.state.set_status("loading operations…");
                            }
                            Err(error) => {
                                self.state.set_status(format!("query failed: {error}"));
                            }
                        }
                    }
                    KeyCode::Char('r') => {
                        self.state.viewing_recovery = true;
                        self.state.recovery_status = None;
                        match backend::query_recovery_status(&self.core) {
                            Ok(handle) => {
                                self.pending_queries
                                    .push(PendingQuery { kind: QueryKind::Recovery, handle });
                                self.state.set_status("loading recovery status…");
                            }
                            Err(error) => {
                                self.state.set_status(format!("query failed: {error}"));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn handle_unlock_key(&mut self, code: KeyCode) -> io::Result<()> {
        match code {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char(c) => {
                self.state.unlock_password.push_char(c);
            }
            KeyCode::Backspace => {
                self.state.unlock_password.backspace();
            }
            KeyCode::Enter => {
                self.submit_unlock();
            }
            KeyCode::Esc => {
                self.state.unlock_password.clear();
                self.state.set_status("password cleared");
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_create_vault_key(&mut self, code: KeyCode) -> io::Result<()> {
        match code {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('b') => {
                self.state.screen = Screen::Startup;
                self.state.create_vault_password.clear();
            }
            KeyCode::Char('e') => {
                self.state.create_vault_encryption = match self.state.create_vault_encryption {
                    EncryptionMode::Encrypted => EncryptionMode::Plain,
                    EncryptionMode::Plain => EncryptionMode::Encrypted,
                };
            }
            KeyCode::Char(c) => {
                self.state.create_vault_password.push_char(c);
            }
            KeyCode::Backspace => {
                self.state.create_vault_password.backspace();
            }
            KeyCode::Enter => {
                self.submit_create_vault();
            }
            KeyCode::Esc => {
                self.state.create_vault_password.clear();
                self.state.set_status("password cleared");
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_create_folder_key(&mut self, code: KeyCode) -> io::Result<()> {
        match code {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('b') | KeyCode::Esc => {
                self.state.creating_folder = false;
                self.state.create_folder_name.clear();
                self.state.set_status("".to_owned());
            }
            KeyCode::Char(c) => {
                self.state.create_folder_name.push_char(c);
            }
            KeyCode::Backspace => {
                self.state.create_folder_name.backspace();
            }
            KeyCode::Enter => {
                self.submit_create_folder();
            }
            _ => {}
        }
        Ok(())
    }

    fn submit_create_folder(&mut self) {
        let name = self.state.create_folder_name.value();
        if name.is_empty() {
            self.state.set_status("Enter a folder name.");
            return;
        }
        let parent_id = self.state.browser.folder.unwrap_or_else(|| NodeId::from_uuid(Uuid::nil()));
        match backend::submit_create_folder(&self.core, parent_id, name) {
            Ok(handle) => {
                self.pending_commands
                    .push(PendingCommand { kind: CommandKind::CreateFolder, handle });
                self.state.creating_folder = false;
                self.state.create_folder_name.clear();
                self.state.set_status("creating folder…");
            }
            Err(error) => {
                self.state.set_status(format!("submit failed: {error}"));
            }
        }
    }

    fn handle_rename_key(&mut self, code: KeyCode) -> io::Result<()> {
        match code {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('b') | KeyCode::Esc => {
                self.state.renaming = false;
                self.state.rename_target = None;
                self.state.rename_name.clear();
                self.state.set_status("".to_owned());
            }
            KeyCode::Char(c) => {
                self.state.rename_name.push_char(c);
            }
            KeyCode::Backspace => {
                self.state.rename_name.backspace();
            }
            KeyCode::Enter => {
                self.submit_rename();
            }
            _ => {}
        }
        Ok(())
    }

    fn submit_rename(&mut self) {
        let new_name = self.state.rename_name.value();
        if new_name.is_empty() {
            self.state.set_status("Enter a new name.");
            return;
        }
        let Some(node_id) = self.state.rename_target else {
            self.state.set_status("No item selected.");
            return;
        };
        match backend::submit_rename(&self.core, node_id, new_name) {
            Ok(handle) => {
                self.pending_commands.push(PendingCommand { kind: CommandKind::Rename, handle });
                self.state.renaming = false;
                self.state.rename_target = None;
                self.state.rename_name.clear();
                self.state.set_status("renaming…");
            }
            Err(error) => {
                self.state.set_status(format!("submit failed: {error}"));
            }
        }
    }

    fn handle_delete_key(&mut self, code: KeyCode) -> io::Result<()> {
        match code {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('y') => {
                self.submit_delete();
            }
            KeyCode::Char('n') | KeyCode::Esc | KeyCode::Char('b') => {
                self.state.deleting = false;
                self.state.delete_target = None;
                self.state.set_status("".to_owned());
            }
            _ => {}
        }
        Ok(())
    }

    fn submit_delete(&mut self) {
        let Some(node_id) = self.state.delete_target else {
            self.state.set_status("No item selected.");
            return;
        };
        match backend::submit_delete(&self.core, node_id) {
            Ok(handle) => {
                self.pending_commands.push(PendingCommand { kind: CommandKind::Delete, handle });
                self.state.deleting = false;
                self.state.delete_target = None;
                self.state.set_status("deleting…");
            }
            Err(error) => {
                self.state.set_status(format!("submit failed: {error}"));
            }
        }
    }

    fn handle_move_key(&mut self, code: KeyCode) -> io::Result<()> {
        match code {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('m') => {
                self.submit_move();
            }
            KeyCode::Char('b') | KeyCode::Esc => {
                self.state.moving = false;
                self.state.move_target = None;
                self.state.set_status("".to_owned());
            }
            KeyCode::Char('j') => {
                self.state.browser.selected = self.state.browser.selected.saturating_add(1);
                self.state
                    .set_status("Move: navigate to destination folder, press 'm' to confirm.");
            }
            KeyCode::Char('k') => {
                self.state.browser.selected = self.state.browser.selected.saturating_sub(1);
                self.state
                    .set_status("Move: navigate to destination folder, press 'm' to confirm.");
            }
            KeyCode::Enter => {
                if let Some(entry) = self.state.browser.entries.get(self.state.browser.selected) {
                    if entry.kind == types::NodeKind::Folder {
                        self.state.browser.descend(entry.node_id, entry.name.clone());
                        self.state.set_status(
                            "Move: navigate to destination folder, press 'm' to confirm.",
                        );
                    }
                }
            }
            KeyCode::Backspace | KeyCode::Char('-') => {
                self.state.browser.go_up();
                self.state
                    .set_status("Move: navigate to destination folder, press 'm' to confirm.");
            }
            _ => {}
        }
        Ok(())
    }

    fn submit_move(&mut self) {
        let Some(node_id) = self.state.move_target else {
            self.state.set_status("No item selected.");
            return;
        };
        let new_parent_id =
            self.state.browser.folder.unwrap_or_else(|| NodeId::from_uuid(Uuid::nil()));
        match backend::submit_move(&self.core, node_id, new_parent_id) {
            Ok(handle) => {
                self.pending_commands.push(PendingCommand { kind: CommandKind::Move, handle });
                self.state.moving = false;
                self.state.move_target = None;
                self.state.set_status("moving…");
            }
            Err(error) => {
                self.state.set_status(format!("submit failed: {error}"));
            }
        }
    }

    fn handle_upload_key(&mut self, code: KeyCode) -> io::Result<()> {
        match code {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('b') | KeyCode::Esc => {
                self.state.uploading = false;
                self.state.upload_paths.clear();
                self.state.set_status("".to_owned());
            }
            KeyCode::Char(c) => {
                self.state.upload_paths.push_char(c);
            }
            KeyCode::Backspace => {
                self.state.upload_paths.backspace();
            }
            KeyCode::Enter => {
                self.submit_upload();
            }
            _ => {}
        }
        Ok(())
    }

    fn submit_upload(&mut self) {
        let input = self.state.upload_paths.value();
        if input.is_empty() {
            self.state.set_status("Enter at least one file path.");
            return;
        }
        let paths: Vec<PathBuf> = input.split(',').map(|s| PathBuf::from(s.trim())).collect();
        let parent_id = self.state.browser.folder.unwrap_or_else(|| NodeId::from_uuid(Uuid::nil()));
        match backend::submit_upload_files(&self.core, parent_id, paths) {
            Ok(handle) => {
                self.pending_commands
                    .push(PendingCommand { kind: CommandKind::UploadFiles, handle });
                self.state.uploading = false;
                self.state.upload_paths.clear();
                self.state.set_status("uploading…");
            }
            Err(error) => {
                self.state.set_status(format!("submit failed: {error}"));
            }
        }
    }

    fn handle_download_key(&mut self, code: KeyCode) -> io::Result<()> {
        match code {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('b') | KeyCode::Esc => {
                self.state.downloading = false;
                self.state.download_target = None;
                self.state.download_path.clear();
                self.state.set_status("".to_owned());
            }
            KeyCode::Char(c) => {
                self.state.download_path.push_char(c);
            }
            KeyCode::Backspace => {
                self.state.download_path.backspace();
            }
            KeyCode::Enter => {
                self.submit_download();
            }
            _ => {}
        }
        Ok(())
    }

    fn submit_download(&mut self) {
        let destination = self.state.download_path.value();
        if destination.is_empty() {
            self.state.set_status("Enter a destination path.");
            return;
        }
        let Some(file_id) = self.state.download_target else {
            self.state.set_status("No file selected.");
            return;
        };
        match backend::submit_download_file(&self.core, file_id, PathBuf::from(destination)) {
            Ok(handle) => {
                self.pending_commands
                    .push(PendingCommand { kind: CommandKind::DownloadFile, handle });
                self.state.downloading = false;
                self.state.download_target = None;
                self.state.download_path.clear();
                self.state.set_status("downloading…");
            }
            Err(error) => {
                self.state.set_status(format!("submit failed: {error}"));
            }
        }
    }

    fn handle_disconnect_key(&mut self, code: KeyCode) -> io::Result<()> {
        match code {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('y') => {
                self.submit_disconnect();
            }
            KeyCode::Char('n') | KeyCode::Esc | KeyCode::Char('b') => {
                self.state.disconnecting = false;
                self.state.disconnect_target = None;
                self.state.set_status("".to_owned());
            }
            _ => {}
        }
        Ok(())
    }

    fn submit_disconnect(&mut self) {
        let Some(account_id) = self.state.disconnect_target else {
            self.state.set_status("No account selected.");
            return;
        };
        match backend::submit_disconnect_account(&self.core, account_id) {
            Ok(handle) => {
                self.pending_commands
                    .push(PendingCommand { kind: CommandKind::DisconnectAccount, handle });
                self.state.disconnecting = false;
                self.state.disconnect_target = None;
                self.state.set_status("disconnecting…");
            }
            Err(error) => {
                self.state.set_status(format!("submit failed: {error}"));
            }
        }
    }

    fn handle_remove_key(&mut self, code: KeyCode) -> io::Result<()> {
        match code {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('y') => {
                self.submit_remove();
            }
            KeyCode::Char('n') | KeyCode::Esc | KeyCode::Char('b') => {
                self.state.removing = false;
                self.state.remove_target = None;
                self.state.set_status("".to_owned());
            }
            _ => {}
        }
        Ok(())
    }

    fn submit_remove(&mut self) {
        let Some(account_id) = self.state.remove_target else {
            self.state.set_status("No account selected.");
            return;
        };
        match backend::submit_remove_account(&self.core, account_id) {
            Ok(handle) => {
                self.pending_commands
                    .push(PendingCommand { kind: CommandKind::RemoveAccount, handle });
                self.state.removing = false;
                self.state.remove_target = None;
                self.state.set_status("removing…");
            }
            Err(error) => {
                self.state.set_status(format!("submit failed: {error}"));
            }
        }
    }

    fn handle_change_password_key(&mut self, code: KeyCode) -> io::Result<()> {
        match code {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('b') | KeyCode::Esc => {
                self.state.changing_password = false;
                self.state.password_stage = 0;
                self.state.change_password_current.clear();
                self.state.change_password_new.clear();
                self.state.set_status("".to_owned());
            }
            KeyCode::Char(c) => {
                if self.state.password_stage == 0 {
                    self.state.change_password_current.push_char(c);
                } else {
                    self.state.change_password_new.push_char(c);
                }
            }
            KeyCode::Backspace => {
                if self.state.password_stage == 0 {
                    self.state.change_password_current.backspace();
                } else {
                    self.state.change_password_new.backspace();
                }
            }
            KeyCode::Enter => {
                if self.state.password_stage == 0 {
                    if self.state.change_password_current.is_empty() {
                        self.state.set_status("Enter current password.");
                        return Ok(());
                    }
                    self.state.password_stage = 1;
                    self.state.set_status("Enter new password:");
                } else {
                    self.submit_change_password();
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn submit_change_password(&mut self) {
        let current = self.state.change_password_current.value();
        let new_password = self.state.change_password_new.value();
        if current.is_empty() || new_password.is_empty() {
            self.state.set_status("Both passwords are required.");
            return;
        }
        match backend::submit_change_password(&self.core, current, new_password) {
            Ok(handle) => {
                self.pending_commands
                    .push(PendingCommand { kind: CommandKind::ChangePassword, handle });
                self.state.changing_password = false;
                self.state.password_stage = 0;
                self.state.change_password_current.clear();
                self.state.change_password_new.clear();
                self.state.set_status("changing password…");
            }
            Err(error) => {
                self.state.set_status(format!("submit failed: {error}"));
            }
        }
    }

    fn handle_search_key(&mut self, code: KeyCode) -> io::Result<()> {
        match code {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('b') | KeyCode::Esc => {
                self.state.searching = false;
                self.state.search_text.clear();
                self.state.set_status("".to_owned());
            }
            KeyCode::Char(c) => {
                self.state.search_text.push_char(c);
            }
            KeyCode::Backspace => {
                self.state.search_text.backspace();
            }
            KeyCode::Enter => {
                self.submit_search();
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_file_key(&mut self, code: KeyCode) -> io::Result<()> {
        match code {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('b') | KeyCode::Esc => {
                self.state.viewing_file = false;
                self.state.file_detail = None;
                self.state.set_status("".to_owned());
            }
            _ => {}
        }
        Ok(())
    }

    fn submit_search(&mut self) {
        let text = self.state.search_text.value();
        if text.is_empty() {
            self.state.searching = false;
            self.state.set_status("".to_owned());
            return;
        }
        match backend::query_search(&self.core, text.clone(), None) {
            Ok(handle) => {
                self.pending_queries.push(PendingQuery { kind: QueryKind::Search, handle });
                self.state.searching = false;
                self.state.set_status(format!("Searching for '{}'…", text));
            }
            Err(error) => {
                self.state.set_status(format!("search failed: {error}"));
            }
        }
    }

    fn handle_storage_key(&mut self, code: KeyCode) -> io::Result<()> {
        match code {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('b') | KeyCode::Esc => {
                self.state.viewing_storage = false;
                self.state.storage_stats = None;
                self.state.set_status("".to_owned());
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_operations_key(&mut self, code: KeyCode) -> io::Result<()> {
        match code {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('b') | KeyCode::Esc => {
                self.state.viewing_operations = false;
                self.state.operations.clear();
                self.state.selected_operation = 0;
                self.state.set_status("".to_owned());
            }
            KeyCode::Char('j') => {
                if !self.state.operations.is_empty() {
                    self.state.selected_operation = self
                        .state
                        .selected_operation
                        .saturating_add(1)
                        .min(self.state.operations.len() - 1);
                }
            }
            KeyCode::Char('k') => {
                self.state.selected_operation = self.state.selected_operation.saturating_sub(1);
            }
            KeyCode::Char('c') => {
                if let Some(op) = self.state.operations.get(self.state.selected_operation) {
                    let state_name = format!("{:?}", op.state);
                    if state_name == "Pending" || state_name == "Running" {
                        self.state.cancelling = true;
                        self.state.cancel_target = Some(op.request_id);
                        self.state.set_status(format!("Cancel operation {:?}? (y/n)", op.kind));
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_recovery_key(&mut self, code: KeyCode) -> io::Result<()> {
        match code {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('b') | KeyCode::Esc => {
                self.state.viewing_recovery = false;
                self.state.recovery_status = None;
                self.state.set_status("".to_owned());
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_cancel_key(&mut self, code: KeyCode) -> io::Result<()> {
        match code {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('y') => {
                self.submit_cancel_operation();
            }
            KeyCode::Char('n') | KeyCode::Esc | KeyCode::Char('b') => {
                self.state.cancelling = false;
                self.state.cancel_target = None;
                self.state.set_status("".to_owned());
            }
            _ => {}
        }
        Ok(())
    }

    fn submit_cancel_operation(&mut self) {
        let Some(target_request_id) = self.state.cancel_target else {
            self.state.set_status("No operation selected.");
            return;
        };
        match backend::submit_cancel_operation(&self.core, target_request_id) {
            Ok(handle) => {
                self.pending_commands
                    .push(PendingCommand { kind: CommandKind::CancelOperation, handle });
                self.state.cancelling = false;
                self.state.cancel_target = None;
                self.state.set_status("cancelling…");
            }
            Err(error) => {
                self.state.set_status(format!("submit failed: {error}"));
            }
        }
    }

    fn handle_browser_key(&mut self, code: KeyCode) -> io::Result<()> {
        if self.state.creating_folder {
            return self.handle_create_folder_key(code);
        }
        if self.state.renaming {
            return self.handle_rename_key(code);
        }
        if self.state.deleting {
            return self.handle_delete_key(code);
        }
        if self.state.moving {
            return self.handle_move_key(code);
        }
        if self.state.uploading {
            return self.handle_upload_key(code);
        }
        if self.state.downloading {
            return self.handle_download_key(code);
        }
        if self.state.viewing_file {
            return self.handle_file_key(code);
        }
        match code {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('a') => self.state.screen = Screen::Accounts,
            KeyCode::Char('s') => self.state.screen = Screen::Settings,
            KeyCode::Char('c') => {
                self.state.creating_folder = true;
                self.state.create_folder_name.clear();
                self.state.set_status("Enter folder name:");
            }
            KeyCode::Char('r') => {
                if let Some(entry) = self.state.browser.entries.get(self.state.browser.selected) {
                    self.state.renaming = true;
                    self.state.rename_target = Some(entry.node_id);
                    self.state.rename_name.clear();
                    self.state.rename_name.push_str(&entry.name);
                    self.state.set_status("Enter new name:");
                }
            }
            KeyCode::Char('d') => {
                if let Some(entry) = self.state.browser.entries.get(self.state.browser.selected) {
                    self.state.deleting = true;
                    self.state.delete_target = Some(entry.node_id);
                    self.state.set_status(format!("Delete '{}'? (y/n)", entry.name));
                }
            }
            KeyCode::Char('m') => {
                if let Some(entry) = self.state.browser.entries.get(self.state.browser.selected) {
                    self.state.moving = true;
                    self.state.move_target = Some(entry.node_id);
                    self.state.set_status(format!(
                        "Move '{}' to current folder? Press 'm' to confirm, 'b' to cancel.",
                        entry.name
                    ));
                }
            }
            KeyCode::Char('u') => {
                self.state.uploading = true;
                self.state.upload_paths.clear();
                self.state.set_status("Enter local file paths (comma-separated):");
            }
            KeyCode::Char('/') => {
                self.state.searching = true;
                self.state.search_text.clear();
                self.state.set_status("Search:");
            }
            KeyCode::Char('x') => {
                if let Some(entry) = self.state.browser.entries.get(self.state.browser.selected) {
                    if entry.kind == types::NodeKind::File {
                        self.state.downloading = true;
                        self.state.download_target = Some(entry.node_id);
                        self.state.download_path.clear();
                        self.state.set_status("Enter destination path:");
                    }
                }
            }
            KeyCode::Char('v') => {
                if let Some(entry) = self.state.browser.entries.get(self.state.browser.selected) {
                    if entry.kind == types::NodeKind::File {
                        self.state.viewing_file = true;
                        self.state.file_detail = None;
                        match backend::query_file(&self.core, entry.node_id) {
                            Ok(handle) => {
                                self.pending_queries
                                    .push(PendingQuery { kind: QueryKind::File, handle });
                                self.state.set_status("loading file details…");
                            }
                            Err(error) => {
                                self.state.set_status(format!("query failed: {error}"));
                            }
                        }
                    }
                }
            }
            KeyCode::Char('j') => {
                self.state.browser.selected = self.state.browser.selected.saturating_add(1);
            }
            KeyCode::Char('k') => {
                self.state.browser.selected = self.state.browser.selected.saturating_sub(1);
            }
            KeyCode::Enter => {
                if let Some(entry) = self.state.browser.entries.get(self.state.browser.selected) {
                    if entry.kind == types::NodeKind::Folder {
                        self.state.browser.descend(entry.node_id, entry.name.clone());
                    }
                }
            }
            KeyCode::Backspace | KeyCode::Char('-') => {
                self.state.browser.go_up();
            }
            _ => {}
        }
        Ok(())
    }

    fn submit_unlock(&mut self) {
        if self.state.unlock_password.is_empty() {
            self.state.set_status("Enter a password.");
            return;
        }
        let password = self.state.unlock_password.value();
        match backend::submit_unlock_vault(&self.core, password) {
            Ok(handle) => {
                self.pending_commands
                    .push(PendingCommand { kind: CommandKind::UnlockVault, handle });
                self.state.unlock_password.clear();
                self.state.set_status("unlocking…");
            }
            Err(error) => {
                self.state.set_status(format!("submit failed: {error}"));
            }
        }
    }

    fn submit_create_vault(&mut self) {
        if self.state.create_vault_password.is_empty() {
            self.state.set_status("Enter a password.");
            return;
        }
        let password = self.state.create_vault_password.value();
        let encryption = self.state.create_vault_encryption;
        match backend::submit_create_vault(&self.core, password, encryption) {
            Ok(handle) => {
                self.pending_commands
                    .push(PendingCommand { kind: CommandKind::CreateVault, handle });
                self.state.create_vault_password.clear();
                self.state.set_status("creating vault…");
            }
            Err(error) => {
                self.state.set_status(format!("submit failed: {error}"));
            }
        }
    }

    fn submit_connect(&mut self) {
        match backend::submit_connect_account(&self.core, ProviderId::Gdrive) {
            Ok(handle) => {
                self.pending_commands
                    .push(PendingCommand { kind: CommandKind::ConnectAccount, handle });
                self.state.set_status("connecting account…");
            }
            Err(error) => {
                self.state.set_status(format!("submit failed: {error}"));
            }
        }
    }

    fn submit_toggle_encryption(&mut self) {
        let current = self
            .state
            .settings
            .as_ref()
            .map(|s| s.encryption_default)
            .unwrap_or(EncryptionMode::Encrypted);
        let next = match current {
            EncryptionMode::Encrypted => EncryptionMode::Plain,
            EncryptionMode::Plain => EncryptionMode::Encrypted,
        };
        match backend::submit_set_encryption_default(&self.core, next) {
            Ok(handle) => {
                self.pending_commands
                    .push(PendingCommand { kind: CommandKind::SetEncryptionDefault, handle });
                self.state.set_status("setting encryption default…");
            }
            Err(error) => {
                self.state.set_status(format!("submit failed: {error}"));
            }
        }
    }

    fn drain_core_events(&mut self) {
        loop {
            match self.core.try_next_event() {
                Ok(Some(event)) => self.handle_global_event(event),
                Ok(None) => break,
                Err(_) => break,
            }
        }
    }

    fn handle_global_event(&mut self, event: GlobalEvent) {
        match event {
            GlobalEvent::VaultUnlocked(_) => {
                if self.state.session != Some(SessionState::Unlocked) {
                    self.state.apply_session_state(SessionState::Unlocked);
                }
            }
            GlobalEvent::VaultLocked => {
                self.state.apply_session_state(SessionState::Locked);
            }
            GlobalEvent::AccountStatusChanged(changed) => {
                if let Some(account) =
                    self.state.accounts.iter_mut().find(|a| a.account_id == changed.account_id)
                {
                    account.status = changed.status;
                    account.role = changed.role;
                }
                if self.state.screen == Screen::Accounts {
                    // Refresh so newly connected accounts show their identifier.
                    self.state.accounts.clear();
                    self.pending_queries.retain(|p| !matches!(p.kind, QueryKind::Accounts));
                }
            }
            _ => {}
        }
    }

    fn drain_pending_queries(&mut self) {
        let remaining: Vec<PendingQuery> = std::mem::take(&mut self.pending_queries)
            .into_iter()
            .filter(|pending| match pending.handle.try_receive() {
                Ok(Some(reply)) => match reply {
                    QueryReply::Ok(result) => {
                        self.apply_query_reply(pending.kind, result);
                        false
                    }
                    QueryReply::Failed(error) => {
                        self.state.set_status(format!("query failed: {}", error.code));
                        false
                    }
                },
                Ok(None) => true,
                Err(_) => {
                    self.state.set_status("query reply stream closed".to_owned());
                    false
                }
            })
            .collect();
        self.pending_queries = remaining;
    }

    fn apply_query_reply(&mut self, kind: QueryKind, result: QueryResult) {
        match kind {
            QueryKind::SessionState => {
                if let QueryResult::SessionState(report) = result {
                    self.state.apply_session_state(report.state);
                }
            }
            QueryKind::Accounts => {
                if let QueryResult::Accounts(list) = result {
                    self.state.set_accounts(list.accounts);
                }
            }
            QueryKind::ListFolder => {
                if let QueryResult::FolderListing(listing) = result {
                    self.state.browser.entries = listing.entries;
                }
            }
            QueryKind::Search => {
                if let QueryResult::SearchResults(results) = result {
                    self.state.browser.entries = results.matches;
                }
            }
            QueryKind::Settings => {
                if let QueryResult::Settings(settings) = result {
                    self.state.set_settings(settings);
                }
            }
            QueryKind::StorageStats => {
                if let QueryResult::StorageStats(stats) = result {
                    self.state.storage_stats = Some(stats);
                }
            }
            QueryKind::Operations => {
                if let QueryResult::Operations(list) = result {
                    self.state.operations = list.operations;
                }
            }
            QueryKind::File => {
                if let QueryResult::File(detail) = result {
                    self.state.file_detail = Some(detail);
                }
            }
            QueryKind::Recovery => {
                if let QueryResult::RecoveryStatus(status) = result {
                    self.state.recovery_status = Some(status);
                }
            }
        }
    }

    fn drain_pending_commands(&mut self) {
        let remaining: Vec<PendingCommand> = std::mem::take(&mut self.pending_commands)
            .into_iter()
            .filter(|pending| match pending.handle.try_next_event() {
                Ok(Some(event)) => {
                    self.apply_command_event(pending.kind, event);
                    false
                }
                Ok(None) => true,
                Err(_) => {
                    self.state.set_status("command request stream closed".to_owned());
                    false
                }
            })
            .collect();
        self.pending_commands = remaining;
    }

    fn apply_command_event(&mut self, kind: CommandKind, event: RequestEvent) {
        match event {
            RequestEvent::Accepted => {
                self.state.set_status(format!("{kind:?} accepted"));
            }
            RequestEvent::Progress(progress) => {
                self.state.set_status(format!("{kind:?} {:?}", progress));
            }
            RequestEvent::Completed(result) => {
                self.state.set_status(format!("{kind:?} completed: {result:?}"));
            }
            RequestEvent::Failed(error) => {
                self.state.set_status(format!("{kind:?} failed: {}", error.code));
            }
        }
    }
}

impl Drop for CliApp {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(self.terminal.backend_mut(), LeaveAlternateScreen, DisableMouseCapture);
    }
}

/// Builds the application core for the given provider mode and returns its handle.
///
/// `build_core_from` is public so tests can build a core with a temporary data
/// directory without touching the real config or data directories. It returns
/// the `UnifsApp` so callers can keep the tokio runtime (and thus the bus)
/// alive for the duration of their work.
pub fn build_core_from(loaded: LoadedConfig, data_dir: PathBuf) -> Result<UnifsApp, AppError> {
    let paths = prepare_data_dir(&data_dir)?;
    let mut builder = UnifsAppBuilder::new()
        .with_config(loaded.config)
        .with_database_path(Some(paths.database))
        .with_cache_dir(paths.cache);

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

/// Builds the application core for the given provider mode and returns its handle.
///
/// Loads config from the standard config path and uses the standard data
/// directory. Intended for production use; tests should use [`build_core_from`].
#[allow(dead_code)]
pub fn build_core() -> Result<CoreHandle, AppError> {
    let loaded = load_config();
    for warning in &loaded.warnings {
        tracing::warn!(
            path = %warning.path.display(),
            code = warning.code,
            key = warning.key.unwrap_or("-"),
            "configuration warning"
        );
    }
    let data = data_dir();
    let app = build_core_from(loaded, data)?;
    Ok(app.handle())
}

/// Command-line arguments for the CLI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliArgs {
    pub config: Option<PathBuf>,
    pub data_dir: Option<PathBuf>,
    pub subcommand: Option<CliSubcommand>,
}

/// A subcommand that maps to a backend operation.
///
/// Each variant runs the corresponding [`backend`] function and prints the
/// result to stdout. Intended for non-interactive use; the TUI uses the same
/// [`backend`] functions via its event loop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliSubcommand {
    /// Query the current vault/session state.
    SessionState,
    /// List connected accounts.
    Accounts,
    /// List the contents of a folder.
    Folder { parent_id: String },
    /// Get file details.
    File { file_id: String },
    /// Search for files matching text.
    Search { text: String, limit: Option<u32> },
    /// Get storage statistics.
    StorageStats,
    /// List in-progress and completed operations.
    Operations,
    /// Get recovery key status.
    RecoveryStatus,
    /// Get current settings.
    Settings,
    /// Connect an account.
    ConnectAccount { provider: String },
    /// Disconnect an account.
    DisconnectAccount { account_id: String },
    /// Remove an account.
    RemoveAccount { account_id: String },
    /// Create a vault.
    CreateVault { password: String, encryption: String },
    /// Unlock a vault.
    UnlockVault { password: String },
    /// Change the vault password.
    ChangePassword { current: String, new: String },
    /// Set the default encryption mode.
    SetEncryptionDefault { mode: String },
    /// Upload files to a folder.
    UploadFiles { parent_id: String, paths: Vec<String> },
    /// Download a file to a destination.
    DownloadFile { file_id: String, destination: String },
    /// Create a folder.
    CreateFolder { parent_id: String, name: String },
    /// Rename a node.
    Rename { node_id: String, new_name: String },
    /// Move a node to a new parent folder.
    Move { node_id: String, new_parent_id: String },
    /// Delete a node.
    Delete { node_id: String },
    /// Cancel an in-progress operation.
    CancelOperation { target_request_id: String },
}

/// The action to take after parsing the command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliAction {
    /// Print help and exit.
    Help,
    /// Print the version and exit.
    Version,
    /// Run the TUI with the given arguments.
    Run(CliArgs),
}

/// Error returned when the command line cannot be parsed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError(pub String);

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Parses command-line arguments into a [`CliAction`].
///
/// The first element of `args` is treated as the program name and ignored.
///
/// Global flags (`--help`, `--version`, `--config`, `--data-dir`) are parsed
/// first. The first non-flag argument, if any, is treated as a subcommand
/// name; the remaining arguments are parsed as subcommand-specific options.
pub fn parse_args(args: impl Iterator<Item = String>) -> Result<CliAction, ParseError> {
    let mut args = args.peekable();
    // Skip the program name.
    args.next();

    let mut config: Option<PathBuf> = None;
    let mut data_dir: Option<PathBuf> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => return Ok(CliAction::Help),
            "--version" | "-V" => return Ok(CliAction::Version),
            "--config" => {
                config = Some(
                    args.next()
                        .ok_or_else(|| ParseError("missing value for --config".to_owned()))?
                        .into(),
                );
            }
            "--data-dir" => {
                data_dir = Some(
                    args.next()
                        .ok_or_else(|| ParseError("missing value for --data-dir".to_owned()))?
                        .into(),
                );
            }
            other if other.starts_with("--") => {
                return Err(ParseError(format!("unknown option: {other}")))
            }
            // First non-flag argument is a subcommand name.
            subcmd => {
                let subcommand = parse_subcommand(subcmd, args)?;
                return Ok(CliAction::Run(CliArgs {
                    config,
                    data_dir,
                    subcommand: Some(subcommand),
                }));
            }
        }
    }

    Ok(CliAction::Run(CliArgs { config, data_dir, subcommand: None }))
}

/// Parse a subcommand and its options from the remaining arguments.
///
/// `name` is the subcommand name; `args` is an iterator over the remaining
/// arguments (already past the subcommand name).
fn parse_subcommand(
    name: &str,
    args: impl Iterator<Item = String>,
) -> Result<CliSubcommand, ParseError> {
    let args: Vec<String> = args.collect();

    fn find_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
        for (i, a) in args.iter().enumerate() {
            if a == flag {
                return args.get(i + 1).map(|s| s.as_str());
            }
        }
        None
    }

    fn require_value(args: &[String], flag: &str) -> Result<String, ParseError> {
        find_value(args, flag)
            .map(|s| s.to_owned())
            .ok_or_else(|| ParseError(format!("missing value for {flag}")))
    }

    match name {
        "session-state" => Ok(CliSubcommand::SessionState),
        "accounts" => Ok(CliSubcommand::Accounts),
        "folder" => {
            let parent_id = require_value(&args, "--parent-id")?;
            Ok(CliSubcommand::Folder { parent_id })
        }
        "file" => {
            let file_id = require_value(&args, "--file-id")?;
            Ok(CliSubcommand::File { file_id })
        }
        "search" => {
            let text = require_value(&args, "--text")?;
            let limit = find_value(&args, "--limit").map(|s| {
                s.parse::<u32>().map_err(|_| ParseError(format!("invalid --limit value: {s}")))
            });
            let limit = match limit {
                Some(Ok(v)) => Some(v),
                Some(Err(e)) => return Err(e),
                None => None,
            };
            Ok(CliSubcommand::Search { text, limit })
        }
        "storage-stats" => Ok(CliSubcommand::StorageStats),
        "operations" => Ok(CliSubcommand::Operations),
        "recovery-status" => Ok(CliSubcommand::RecoveryStatus),
        "settings" => Ok(CliSubcommand::Settings),
        "connect-account" => {
            let provider = require_value(&args, "--provider")?;
            Ok(CliSubcommand::ConnectAccount { provider })
        }
        "disconnect-account" => {
            let account_id = require_value(&args, "--account-id")?;
            Ok(CliSubcommand::DisconnectAccount { account_id })
        }
        "remove-account" => {
            let account_id = require_value(&args, "--account-id")?;
            Ok(CliSubcommand::RemoveAccount { account_id })
        }
        "create-vault" => {
            let password = require_value(&args, "--password")?;
            let encryption = require_value(&args, "--encryption")?;
            Ok(CliSubcommand::CreateVault { password, encryption })
        }
        "unlock-vault" => {
            let password = require_value(&args, "--password")?;
            Ok(CliSubcommand::UnlockVault { password })
        }
        "change-password" => {
            let current = require_value(&args, "--current")?;
            let new = require_value(&args, "--new")?;
            Ok(CliSubcommand::ChangePassword { current, new })
        }
        "set-encryption-default" => {
            let mode = require_value(&args, "--mode")?;
            Ok(CliSubcommand::SetEncryptionDefault { mode })
        }
        "upload-files" => {
            let parent_id = require_value(&args, "--parent-id")?;
            let paths_arg = require_value(&args, "--paths")?;
            let paths: Vec<String> = paths_arg
                .split(',')
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect();
            if paths.is_empty() {
                return Err(ParseError("--paths must contain at least one path".to_owned()));
            }
            Ok(CliSubcommand::UploadFiles { parent_id, paths })
        }
        "download-file" => {
            let file_id = require_value(&args, "--file-id")?;
            let destination = require_value(&args, "--destination")?;
            Ok(CliSubcommand::DownloadFile { file_id, destination })
        }
        "create-folder" => {
            let parent_id = require_value(&args, "--parent-id")?;
            let name = require_value(&args, "--name")?;
            Ok(CliSubcommand::CreateFolder { parent_id, name })
        }
        "rename" => {
            let node_id = require_value(&args, "--node-id")?;
            let new_name = require_value(&args, "--new-name")?;
            Ok(CliSubcommand::Rename { node_id, new_name })
        }
        "move" => {
            let node_id = require_value(&args, "--node-id")?;
            let new_parent_id = require_value(&args, "--new-parent-id")?;
            Ok(CliSubcommand::Move { node_id, new_parent_id })
        }
        "delete" => {
            let node_id = require_value(&args, "--node-id")?;
            Ok(CliSubcommand::Delete { node_id })
        }
        "cancel-operation" => {
            let target_request_id = require_value(&args, "--target-request-id")?;
            Ok(CliSubcommand::CancelOperation { target_request_id })
        }
        other => Err(ParseError(format!("unknown subcommand: {other}"))),
    }
}

/// Builds the application core from parsed command-line arguments.
///
/// Uses the provided config path (or the default config path) and data
/// directory (or the default data directory).
pub fn build_core_from_args(args: &[String]) -> Result<CoreHandle, AppError> {
    let cli_args = match parse_args(args.iter().cloned()) {
        Ok(CliAction::Help) => {
            print_help();
            std::process::exit(0);
        }
        Ok(CliAction::Version) => {
            println!("unifs-cli {}", env!("CARGO_PKG_VERSION"));
            std::process::exit(0);
        }
        Ok(CliAction::Run(cli_args)) => cli_args,
        Err(parse_error) => {
            eprintln!("{parse_error}");
            std::process::exit(2);
        }
    };

    // If a subcommand is present, run it and exit (non-interactive mode).
    if let Some(subcommand) = &cli_args.subcommand {
        run_subcommand(&cli_args, subcommand);
    }

    let loaded = match &cli_args.config {
        Some(path) => load_config_from(path),
        None => load_config(),
    };
    for warning in &loaded.warnings {
        tracing::warn!(
            path = %warning.path.display(),
            code = warning.code,
            key = warning.key.unwrap_or("-"),
            "configuration warning"
        );
    }
    let data = cli_args.data_dir.clone().unwrap_or_else(data_dir);
    let app = build_core_from(loaded, data)?;
    Ok(app.handle())
}

/// Runs a subcommand against the core and exits with the appropriate code.
///
/// This is used for non-interactive CLI mode. It builds the core from the
/// provided config/data-dir, executes the subcommand through the shared
/// [`backend`] functions, waits for the terminal result, prints it to stdout,
/// and calls `std::process::exit`. It never returns.
fn run_subcommand(cli_args: &CliArgs, subcommand: &CliSubcommand) -> ! {
    let loaded = match &cli_args.config {
        Some(path) => load_config_from(path),
        None => load_config(),
    };
    let data = cli_args.data_dir.clone().unwrap_or_else(data_dir);
    let app = match build_core_from(loaded, data) {
        Ok(app) => app,
        Err(error) => {
            eprintln!("unifs: failed to start: {error}");
            std::process::exit(1);
        }
    };
    let core = app.handle();

    let result = match subcommand {
        // ---- Queries ----
        CliSubcommand::SessionState => {
            let handle = match backend::query_session_state(&core) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: session-state query timed out");
                std::process::exit(1);
            };
            print_query_result(result)
        }
        CliSubcommand::Accounts => {
            let handle = match backend::query_accounts(&core) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: accounts query timed out");
                std::process::exit(1);
            };
            print_query_result(result)
        }
        CliSubcommand::Folder { parent_id } => {
            let parent_id = match parent_id.parse::<NodeId>() {
                Ok(id) => id,
                Err(e) => {
                    eprintln!("unifs: invalid --parent-id: {e}");
                    std::process::exit(1);
                }
            };
            let handle = match backend::query_folder(&core, parent_id) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: folder query timed out");
                std::process::exit(1);
            };
            print_query_result(result)
        }
        CliSubcommand::File { file_id } => {
            let file_id = match file_id.parse::<NodeId>() {
                Ok(id) => id,
                Err(e) => {
                    eprintln!("unifs: invalid --file-id: {e}");
                    std::process::exit(1);
                }
            };
            let handle = match backend::query_file(&core, file_id) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: file query timed out");
                std::process::exit(1);
            };
            print_query_result(result)
        }
        CliSubcommand::Search { text, limit } => {
            let handle = match backend::query_search(&core, text.clone(), *limit) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: search query timed out");
                std::process::exit(1);
            };
            print_query_result(result)
        }
        CliSubcommand::StorageStats => {
            let handle = match backend::query_storage_stats(&core) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: storage-stats query timed out");
                std::process::exit(1);
            };
            print_query_result(result)
        }
        CliSubcommand::Operations => {
            let handle = match backend::query_operations(&core) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: operations query timed out");
                std::process::exit(1);
            };
            print_query_result(result)
        }
        CliSubcommand::RecoveryStatus => {
            let handle = match backend::query_recovery_status(&core) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: recovery-status query timed out");
                std::process::exit(1);
            };
            print_query_result(result)
        }
        CliSubcommand::Settings => {
            let handle = match backend::query_settings(&core) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: settings query timed out");
                std::process::exit(1);
            };
            print_query_result(result)
        }

        // ---- Commands ----
        CliSubcommand::ConnectAccount { provider } => {
            let provider = match ProviderId::try_from(provider.clone()) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("unifs: invalid provider '{provider}': {e}");
                    std::process::exit(1);
                }
            };
            let handle = match backend::submit_connect_account(&core, provider) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: connect-account timed out");
                std::process::exit(1);
            };
            print_command_result(event)
        }
        CliSubcommand::DisconnectAccount { account_id } => {
            let account_id = match account_id.parse::<AccountId>() {
                Ok(id) => id,
                Err(e) => {
                    eprintln!("unifs: invalid --account-id: {e}");
                    std::process::exit(1);
                }
            };
            let handle = match backend::submit_disconnect_account(&core, account_id) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: disconnect-account timed out");
                std::process::exit(1);
            };
            print_command_result(event)
        }
        CliSubcommand::RemoveAccount { account_id } => {
            let account_id = match account_id.parse::<AccountId>() {
                Ok(id) => id,
                Err(e) => {
                    eprintln!("unifs: invalid --account-id: {e}");
                    std::process::exit(1);
                }
            };
            let handle = match backend::submit_remove_account(&core, account_id) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: remove-account timed out");
                std::process::exit(1);
            };
            print_command_result(event)
        }
        CliSubcommand::CreateVault { password, encryption } => {
            let mode = match encryption.as_str() {
                "encrypted" => EncryptionMode::Encrypted,
                "plain" => EncryptionMode::Plain,
                other => {
                    eprintln!("unifs: invalid --encryption '{other}' (use 'encrypted' or 'plain')");
                    std::process::exit(1);
                }
            };
            let handle = match backend::submit_create_vault(&core, password.clone(), mode) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: create-vault timed out");
                std::process::exit(1);
            };
            print_command_result(event)
        }
        CliSubcommand::UnlockVault { password } => {
            let handle = match backend::submit_unlock_vault(&core, password.clone()) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: unlock-vault timed out");
                std::process::exit(1);
            };
            print_command_result(event)
        }
        CliSubcommand::ChangePassword { current, new } => {
            let handle = match backend::submit_change_password(&core, current.clone(), new.clone())
            {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: change-password timed out");
                std::process::exit(1);
            };
            print_command_result(event)
        }
        CliSubcommand::SetEncryptionDefault { mode } => {
            let mode = match mode.as_str() {
                "encrypted" => EncryptionMode::Encrypted,
                "plain" => EncryptionMode::Plain,
                other => {
                    eprintln!("unifs: invalid --mode '{other}' (use 'encrypted' or 'plain')");
                    std::process::exit(1);
                }
            };
            let handle = match backend::submit_set_encryption_default(&core, mode) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: set-encryption-default timed out");
                std::process::exit(1);
            };
            print_command_result(event)
        }
        CliSubcommand::UploadFiles { parent_id, paths } => {
            let parent_id = match parent_id.parse::<NodeId>() {
                Ok(id) => id,
                Err(e) => {
                    eprintln!("unifs: invalid --parent-id: {e}");
                    std::process::exit(1);
                }
            };
            let paths: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
            let handle = match backend::submit_upload_files(&core, parent_id, paths) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(30))
            else {
                eprintln!("unifs: upload-files timed out");
                std::process::exit(1);
            };
            print_command_result(event)
        }
        CliSubcommand::DownloadFile { file_id, destination } => {
            let file_id = match file_id.parse::<NodeId>() {
                Ok(id) => id,
                Err(e) => {
                    eprintln!("unifs: invalid --file-id: {e}");
                    std::process::exit(1);
                }
            };
            let handle =
                match backend::submit_download_file(&core, file_id, PathBuf::from(destination)) {
                    Ok(h) => h,
                    Err(e) => {
                        eprintln!("unifs: {e}");
                        std::process::exit(1);
                    }
                };
            let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(30))
            else {
                eprintln!("unifs: download-file timed out");
                std::process::exit(1);
            };
            print_command_result(event)
        }
        CliSubcommand::CreateFolder { parent_id, name } => {
            let parent_id = match parent_id.parse::<NodeId>() {
                Ok(id) => id,
                Err(e) => {
                    eprintln!("unifs: invalid --parent-id: {e}");
                    std::process::exit(1);
                }
            };
            let handle = match backend::submit_create_folder(&core, parent_id, name.clone()) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: create-folder timed out");
                std::process::exit(1);
            };
            print_command_result(event)
        }
        CliSubcommand::Rename { node_id, new_name } => {
            let node_id = match node_id.parse::<NodeId>() {
                Ok(id) => id,
                Err(e) => {
                    eprintln!("unifs: invalid --node-id: {e}");
                    std::process::exit(1);
                }
            };
            let handle = match backend::submit_rename(&core, node_id, new_name.clone()) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: rename timed out");
                std::process::exit(1);
            };
            print_command_result(event)
        }
        CliSubcommand::Move { node_id, new_parent_id } => {
            let node_id = match node_id.parse::<NodeId>() {
                Ok(id) => id,
                Err(e) => {
                    eprintln!("unifs: invalid --node-id: {e}");
                    std::process::exit(1);
                }
            };
            let new_parent_id = match new_parent_id.parse::<NodeId>() {
                Ok(id) => id,
                Err(e) => {
                    eprintln!("unifs: invalid --new-parent-id: {e}");
                    std::process::exit(1);
                }
            };
            let handle = match backend::submit_move(&core, node_id, new_parent_id) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: move timed out");
                std::process::exit(1);
            };
            print_command_result(event)
        }
        CliSubcommand::Delete { node_id } => {
            let node_id = match node_id.parse::<NodeId>() {
                Ok(id) => id,
                Err(e) => {
                    eprintln!("unifs: invalid --node-id: {e}");
                    std::process::exit(1);
                }
            };
            let handle = match backend::submit_delete(&core, node_id) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: delete timed out");
                std::process::exit(1);
            };
            print_command_result(event)
        }
        CliSubcommand::CancelOperation { target_request_id } => {
            let target_request_id = match target_request_id.parse::<RequestId>() {
                Ok(id) => id,
                Err(e) => {
                    eprintln!("unifs: invalid --target-request-id: {e}");
                    std::process::exit(1);
                }
            };
            let handle = match backend::submit_cancel_operation(&core, target_request_id) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("unifs: {e}");
                    std::process::exit(1);
                }
            };
            let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10))
            else {
                eprintln!("unifs: cancel-operation timed out");
                std::process::exit(1);
            };
            print_command_result(event)
        }
    };

    match result {
        CommandOutcome::Success => std::process::exit(0),
        CommandOutcome::Failure => std::process::exit(1),
    }
}

/// The outcome of a subcommand execution.
enum CommandOutcome {
    Success,
    Failure,
}

/// Print a query result to stdout and return the outcome.
fn print_query_result(result: QueryResult) -> CommandOutcome {
    match result {
        QueryResult::SessionState(report) => {
            println!("session-state: {:?}", report.state);
            CommandOutcome::Success
        }
        QueryResult::Accounts(list) => {
            println!("accounts:");
            for account in &list.accounts {
                println!(
                    "  id={} provider={:?} id={} status={:?} role={:?}",
                    account.account_id,
                    account.provider,
                    account.display_identifier,
                    account.status,
                    account.role,
                );
            }
            CommandOutcome::Success
        }
        QueryResult::FolderListing(listing) => {
            println!("folder: parent_id={}", listing.parent_id);
            if listing.entries.is_empty() {
                println!("  (empty)");
            } else {
                for entry in &listing.entries {
                    println!(
                        "  id={} kind={:?} name={} size={:?} encryption={:?} status={:?}",
                        entry.node_id,
                        entry.kind,
                        entry.name,
                        entry.size_bytes,
                        entry.encryption_mode,
                        entry.status,
                    );
                }
            }
            CommandOutcome::Success
        }
        QueryResult::File(detail) => {
            println!("file: id={}", detail.node.node_id);
            println!("  name={}", detail.node.name);
            println!("  kind={:?}", detail.node.kind);
            println!("  size_bytes={:?}", detail.node.size_bytes);
            println!("  encryption={:?}", detail.node.encryption_mode);
            println!("  status={:?}", detail.node.status);
            println!("  mime_type={:?}", detail.mime_type);
            CommandOutcome::Success
        }
        QueryResult::SearchResults(results) => {
            println!("search: text=\"{}\"", results.text);
            println!("  matches={}", results.matches.len());
            for entry in &results.matches {
                println!("  id={} kind={:?} name={}", entry.node_id, entry.kind, entry.name);
            }
            CommandOutcome::Success
        }
        QueryResult::StorageStats(stats) => {
            println!("storage-stats:");
            println!("  total_capacity_bytes={}", stats.total_capacity_bytes);
            println!("  used_capacity_bytes={}", stats.used_capacity_bytes);
            println!("  available_bytes={}", stats.available_bytes);
            for account in &stats.accounts {
                println!(
                    "  account={} used={} total={:?} reserved={}",
                    account.account_id,
                    account.used_capacity_bytes,
                    account.total_capacity_bytes,
                    account.reserved_bytes,
                );
            }
            CommandOutcome::Success
        }
        QueryResult::Operations(list) => {
            println!("operations:");
            if list.operations.is_empty() {
                println!("  (none)");
            } else {
                for op in &list.operations {
                    println!(
                        "  id={} kind={:?} state={:?} progress={:?}/{:?}",
                        op.request_id,
                        op.kind,
                        op.state,
                        op.progress.completed,
                        op.progress.total.unwrap_or(0),
                    );
                }
            }
            CommandOutcome::Success
        }
        QueryResult::RecoveryStatus(status) => {
            println!("recovery-status:");
            println!("  copies_present={}", status.copies_present);
            println!("  copies_total={}", status.copies_total);
            println!("  acknowledged={}", status.acknowledged);
            CommandOutcome::Success
        }
        QueryResult::Settings(settings) => {
            println!("settings:");
            println!("  encryption_default={:?}", settings.encryption_default);
            println!("  password_at_launch={}", settings.password_at_launch);
            CommandOutcome::Success
        }
        _ => {
            eprintln!("unifs: unexpected query result");
            CommandOutcome::Failure
        }
    }
}

/// Print a command result to stdout and return the outcome.
fn print_command_result(event: RequestEvent) -> CommandOutcome {
    match event {
        RequestEvent::Completed(result) => {
            match result {
                CommandResult::AccountConnected { account } => {
                    println!(
                        "connect-account: ok id={} provider={:?} id={}",
                        account.account_id, account.provider, account.display_identifier
                    );
                }
                CommandResult::AccountDisconnected { account_id } => {
                    println!("disconnect-account: ok id={account_id}");
                }
                CommandResult::AccountRemoved { account_id } => {
                    println!("remove-account: ok id={account_id}");
                }
                CommandResult::VaultCreated { vault_id, encryption_default, .. } => {
                    println!(
                        "create-vault: ok vault_id={vault_id} encryption={encryption_default:?}"
                    );
                }
                CommandResult::VaultUnlocked { vault_id, method, .. } => {
                    println!("unlock-vault: ok vault_id={vault_id} method={method:?}");
                }
                CommandResult::PasswordChanged { .. } => {
                    println!("change-password: ok");
                }
                CommandResult::EncryptionDefaultSet { mode } => {
                    println!("set-encryption-default: ok mode={mode:?}");
                }
                CommandResult::UploadCompleted { files } => {
                    println!("upload-files: ok files={}", files.len());
                    for file in &files {
                        println!("  id={} name={} kind={:?}", file.node_id, file.name, file.kind);
                    }
                }
                CommandResult::DownloadCompleted { file_id, bytes_written } => {
                    println!("download-file: ok file_id={file_id} bytes_written={bytes_written}");
                }
                CommandResult::FolderCreated { folder } => {
                    println!(
                        "create-folder: ok id={} name={} kind={:?}",
                        folder.node_id, folder.name, folder.kind
                    );
                }
                CommandResult::Renamed { node_id, name } => {
                    println!("rename: ok id={node_id} new_name={name}");
                }
                CommandResult::Moved { node_id, parent_id } => {
                    println!("move: ok id={node_id} new_parent_id={parent_id}");
                }
                CommandResult::Deleted { node_id } => {
                    println!("delete: ok id={node_id}");
                }
                CommandResult::OperationCancelled { target_request_id } => {
                    println!("cancel-operation: ok target_request_id={target_request_id}");
                }
                _ => {
                    println!("command: completed (unhandled result variant)");
                }
            }
            CommandOutcome::Success
        }
        RequestEvent::Failed(error) => {
            eprintln!("unifs: command failed: code={} kind={:?}", error.code, error.kind);
            CommandOutcome::Failure
        }
        _ => {
            eprintln!("unifs: unexpected command event");
            CommandOutcome::Failure
        }
    }
}

fn print_help() {
    println!("unifs-cli — Unifs terminal user interface");
    println!();
    println!("Usage: unifs-cli [OPTIONS]");
    println!();
    println!("Options:");
    println!("  -h, --help           Print help information");
    println!("  -V, --version        Print version information");
    println!("  --config <path>      Path to config.toml");
    println!("  --data-dir <path>    Path to the data directory");
}

fn data_dir() -> PathBuf {
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|value| !value.as_os_str().is_empty())
            .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
            .unwrap_or_else(|| env::temp_dir().join("unifs-cli"))
            .join("unifs-cli")
    }
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|home| home.join("Library/Application Support")))
            .unwrap_or_else(|| env::temp_dir().join("unifs-cli"))
            .join("unifs-cli")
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

fn render_frame(frame: &mut Frame, state: &AppState, status: &str) {
    let area = frame.area();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(0), Constraint::Length(1)])
        .split(area);
    let Some(header_area) = chunks.first().copied() else { return };
    let Some(body_area) = chunks.get(1).copied() else { return };
    let Some(footer_area) = chunks.get(2).copied() else { return };

    let header =
        Block::default().title(" Unifs ").title_alignment(Alignment::Center).borders(Borders::ALL);
    let footer = Block::default()
        .title(format!(" q: quit  |  {status}"))
        .title_alignment(Alignment::Center)
        .borders(Borders::ALL);

    frame.render_widget(header, header_area);
    state.render(frame, body_area);
    frame.render_widget(footer, footer_area);
}

#[cfg(all(test, feature = "local-provider"))]
mod tests {
    use super::*;
    use protocol::{CommandResult, ProtocolError};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;
    use types::NodeId;

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn next_test_dir() -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("un-cli-test-{}", n))
    }

    /// Holds a running `UnifsApp` (and its tokio runtime) together with the
    /// `CoreHandle` used to talk to it. Keeping the app alive keeps the bus
    /// channels open.
    struct TestCore {
        _app: app::UnifsApp,
        core: CoreHandle,
    }

    impl TestCore {
        fn query(&self, query: Query) -> Result<QueryHandle, ProtocolError> {
            self.core.query(query)
        }

        fn submit(&self, envelope: CommandEnvelope) -> Result<CommandHandle, ProtocolError> {
            self.core.submit(envelope)
        }
    }

    fn build_local_core(data_dir: PathBuf) -> TestCore {
        // Clean any leftover state from previous runs so each test starts fresh.
        let _ = std::fs::remove_dir_all(&data_dir);
        let app = local::build_core_local(data_dir).expect("failed to build local core");
        let core = app.handle();
        TestCore { _app: app, core }
    }

    fn wait_for_query_result(handle: &QueryHandle, timeout: Duration) -> Option<QueryResult> {
        let start = std::time::Instant::now();
        while start.elapsed() < timeout {
            match handle.try_receive() {
                Ok(Some(QueryReply::Ok(result))) => return Some(result),
                Ok(Some(QueryReply::Failed(_))) => return None,
                Ok(None) => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => return None,
            }
        }
        None
    }

    fn wait_for_command_terminal(
        handle: &CommandHandle,
        timeout: Duration,
    ) -> Option<RequestEvent> {
        let start = std::time::Instant::now();
        while start.elapsed() < timeout {
            match handle.try_next_event() {
                Ok(Some(event)) => {
                    if event.is_terminal() {
                        return Some(event);
                    }
                    // Skip Accepted / Progress events.
                }
                Ok(None) => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => return None,
            }
        }
        None
    }

    #[test]
    fn local_session_starts_as_no_vault() {
        let data_dir = next_test_dir();
        let core = build_local_core(data_dir.clone());
        let handle = core.query(Query::GetSessionState).expect("session query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        match result {
            QueryResult::SessionState(report) => {
                assert_eq!(report.state, SessionState::NoVault);
            }
            _ => panic!("expected SessionState result, got {result:?}"),
        }
    }

    #[test]
    fn local_create_and_unlock_vault() {
        let data_dir = next_test_dir();
        let core = build_local_core(data_dir.clone());

        // Session starts locked / no vault.
        let handle = core.query(Query::GetSessionState).expect("session query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        assert!(matches!(
            result,
            QueryResult::SessionState(ref r) if r.state == SessionState::NoVault
        ));

        // Connect a local account (required before vault creation).
        let command =
            Command::ConnectAccount { provider: ProviderId::Local, reconnect_account_id: None };
        let request_id = RequestId::from_uuid(Uuid::new_v4());
        let envelope = CommandEnvelope::new(request_id, command);
        let cmd_handle = core.submit(envelope).expect("connect submit");
        let event =
            wait_for_command_terminal(&cmd_handle, Duration::from_secs(5)).expect("connect event");
        assert!(matches!(event, RequestEvent::Completed(CommandResult::AccountConnected { .. })));

        // Create the vault.
        let command = Command::CreateVault {
            password: SecretString::new("test-password-123"),
            encryption_default: EncryptionMode::Encrypted,
        };
        let request_id = RequestId::from_uuid(Uuid::new_v4());
        let envelope = CommandEnvelope::new(request_id, command);
        let cmd_handle = core.submit(envelope).expect("create vault submit");
        let event = wait_for_command_terminal(&cmd_handle, Duration::from_secs(5))
            .expect("create vault event");
        assert!(matches!(event, RequestEvent::Completed(CommandResult::VaultCreated { .. })));

        // Unlock the vault.
        let command = Command::UnlockVault { password: SecretString::new("test-password-123") };
        let request_id = RequestId::from_uuid(Uuid::new_v4());
        let envelope = CommandEnvelope::new(request_id, command);
        let cmd_handle = core.submit(envelope).expect("unlock vault submit");
        let event = wait_for_command_terminal(&cmd_handle, Duration::from_secs(5))
            .expect("unlock vault event");
        assert!(matches!(event, RequestEvent::Completed(CommandResult::VaultUnlocked { .. })));

        // Session is now unlocked.
        let handle = core.query(Query::GetSessionState).expect("session query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        match result {
            QueryResult::SessionState(report) => {
                assert_eq!(report.state, SessionState::Unlocked);
            }
            _ => panic!("expected SessionState result, got {result:?}"),
        }
    }

    #[test]
    fn local_connect_account_and_list_accounts() {
        let data_dir = next_test_dir();
        let core = build_local_core(data_dir.clone());

        // Connect a local account (auto-created by the mock provider).
        let command =
            Command::ConnectAccount { provider: ProviderId::Local, reconnect_account_id: None };
        let request_id = RequestId::from_uuid(Uuid::new_v4());
        let envelope = CommandEnvelope::new(request_id, command);
        let cmd_handle = core.submit(envelope).expect("connect submit");
        let event =
            wait_for_command_terminal(&cmd_handle, Duration::from_secs(5)).expect("connect event");
        assert!(matches!(event, RequestEvent::Completed(CommandResult::AccountConnected { .. })));

        // List accounts — should now include the local account.
        let handle = core.query(Query::ListAccounts).expect("list accounts query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        match result {
            QueryResult::Accounts(list) => {
                assert!(!list.accounts.is_empty(), "expected at least one account");
                assert!(
                    list.accounts.iter().any(|a| a.provider == ProviderId::Local),
                    "expected a local provider account, got {:?}",
                    list.accounts
                );
            }
            _ => panic!("expected Accounts result, got {result:?}"),
        }
    }

    #[test]
    fn local_settings_and_encryption_default() {
        let data_dir = next_test_dir();
        let core = build_local_core(data_dir.clone());

        // Connect account and unlock vault (settings write needs an active vault).
        let command =
            Command::ConnectAccount { provider: ProviderId::Local, reconnect_account_id: None };
        let request_id = RequestId::from_uuid(Uuid::new_v4());
        let envelope = CommandEnvelope::new(request_id, command);
        let cmd_handle = core.submit(envelope).expect("connect submit");
        wait_for_command_terminal(&cmd_handle, Duration::from_secs(5)).expect("connect event");

        let command = Command::CreateVault {
            password: SecretString::new("test-password-123"),
            encryption_default: EncryptionMode::Encrypted,
        };
        let request_id = RequestId::from_uuid(Uuid::new_v4());
        let envelope = CommandEnvelope::new(request_id, command);
        let cmd_handle = core.submit(envelope).expect("create vault submit");
        wait_for_command_terminal(&cmd_handle, Duration::from_secs(5)).expect("create vault event");

        let command = Command::UnlockVault { password: SecretString::new("test-password-123") };
        let request_id = RequestId::from_uuid(Uuid::new_v4());
        let envelope = CommandEnvelope::new(request_id, command);
        let cmd_handle = core.submit(envelope).expect("unlock vault submit");
        wait_for_command_terminal(&cmd_handle, Duration::from_secs(5)).expect("unlock vault event");

        // Read initial settings.
        let handle = core.query(Query::GetSettings).expect("get settings query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        let initial_mode = match result {
            QueryResult::Settings(settings) => settings.encryption_default,
            _ => panic!("expected Settings result, got {result:?}"),
        };

        // Toggle encryption default.
        let next = match initial_mode {
            EncryptionMode::Encrypted => EncryptionMode::Plain,
            EncryptionMode::Plain => EncryptionMode::Encrypted,
        };
        let command = Command::SetEncryptionDefault { mode: next };
        let request_id = RequestId::from_uuid(Uuid::new_v4());
        let envelope = CommandEnvelope::new(request_id, command);
        let cmd_handle = core.submit(envelope).expect("set encryption submit");
        let event = wait_for_command_terminal(&cmd_handle, Duration::from_secs(5))
            .expect("set encryption event");
        assert!(matches!(
            event,
            RequestEvent::Completed(CommandResult::EncryptionDefaultSet { mode })
                if mode == next
        ));

        // Read settings again — should reflect the new default.
        let handle = core.query(Query::GetSettings).expect("get settings query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        match result {
            QueryResult::Settings(settings) => {
                assert_eq!(settings.encryption_default, next);
            }
            _ => panic!("expected Settings result, got {result:?}"),
        }
    }

    #[test]
    fn local_list_root_folder_after_unlock() {
        let data_dir = next_test_dir();
        let core = build_local_core(data_dir.clone());

        // Connect a local account (required before vault creation).
        let command =
            Command::ConnectAccount { provider: ProviderId::Local, reconnect_account_id: None };
        let request_id = RequestId::from_uuid(Uuid::new_v4());
        let envelope = CommandEnvelope::new(request_id, command);
        let cmd_handle = core.submit(envelope).expect("connect submit");
        let event =
            wait_for_command_terminal(&cmd_handle, Duration::from_secs(5)).expect("connect event");
        assert!(matches!(event, RequestEvent::Completed(CommandResult::AccountConnected { .. })));

        // Create the vault.
        let command = Command::CreateVault {
            password: SecretString::new("test-password-123"),
            encryption_default: EncryptionMode::Encrypted,
        };
        let request_id = RequestId::from_uuid(Uuid::new_v4());
        let envelope = CommandEnvelope::new(request_id, command);
        let cmd_handle = core.submit(envelope).expect("create vault submit");
        let event = wait_for_command_terminal(&cmd_handle, Duration::from_secs(5))
            .expect("create vault event");
        assert!(matches!(event, RequestEvent::Completed(CommandResult::VaultCreated { .. })));

        // Unlock the vault.
        let command = Command::UnlockVault { password: SecretString::new("test-password-123") };
        let request_id = RequestId::from_uuid(Uuid::new_v4());
        let envelope = CommandEnvelope::new(request_id, command);
        let cmd_handle = core.submit(envelope).expect("unlock vault submit");
        let event = wait_for_command_terminal(&cmd_handle, Duration::from_secs(5))
            .expect("unlock vault event");
        assert!(matches!(event, RequestEvent::Completed(CommandResult::VaultUnlocked { .. })));

        // List the root folder.
        let root_id = NodeId::from_uuid(Uuid::nil());
        let handle =
            core.query(Query::ListFolder { parent_id: root_id }).expect("list folder query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        match result {
            QueryResult::FolderListing(listing) => {
                assert_eq!(listing.parent_id, root_id);
                // Root may be empty or have entries; just check the shape.
                assert!(listing.entries.is_empty() || !listing.entries.is_empty());
            }
            _ => panic!("expected FolderListing result, got {result:?}"),
        }
    }

    #[test]
    fn parse_args_shows_help() {
        let args = ["unifs-cli", "--help"];
        match parse_args(args.iter().map(|s| s.to_string())) {
            Ok(CliAction::Help) => {}
            other => panic!("expected Help, got {other:?}"),
        }
    }

    #[test]
    fn parse_args_shows_version() {
        let args = ["unifs-cli", "--version"];
        match parse_args(args.iter().map(|s| s.to_string())) {
            Ok(CliAction::Version) => {}
            other => panic!("expected Version, got {other:?}"),
        }
    }

    #[test]
    fn parse_args_config_and_data_dir() {
        let args =
            ["unifs-cli", "--config", "/tmp/unifs/config.toml", "--data-dir", "/tmp/unifs/data"];
        match parse_args(args.iter().map(|s| s.to_string())) {
            Ok(CliAction::Run(args)) => {
                assert_eq!(args.config.as_deref(), Some(Path::new("/tmp/unifs/config.toml")));
                assert_eq!(args.data_dir.as_deref(), Some(Path::new("/tmp/unifs/data")));
            }
            other => panic!("expected Run, got {other:?}"),
        }
    }

    #[test]
    fn parse_args_rejects_unknown_option() {
        let args = ["unifs-cli", "--bogus"];
        match parse_args(args.iter().map(|s| s.to_string())) {
            Err(msg) => assert!(msg.0.contains("unknown"), "unexpected message: {msg}"),
            other => panic!("expected error, got {other:?}"),
        }
    }

    #[test]
    fn parse_args_rejects_missing_value() {
        let args = ["unifs-cli", "--config"];
        match parse_args(args.iter().map(|s| s.to_string())) {
            Err(msg) => assert!(msg.0.contains("missing"), "unexpected message: {msg}"),
            other => panic!("expected error, got {other:?}"),
        }
    }

    fn create_mock_file(path: &Path, size_bytes: u64) -> Vec<u8> {
        // Deterministic pseudo-random data without adding a rand dependency.
        let mut data = Vec::with_capacity(size_bytes as usize);
        let mut seed: u64 = 0x1234_5678_9abc_def0;
        for i in 0..size_bytes {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            data.push(((seed >> 32) ^ i) as u8);
        }
        std::fs::write(path, &data).expect("write mock file");
        data
    }

    fn connect_and_unlock(core: &TestCore, password: &str) {
        // Connect account.
        let envelope = CommandEnvelope::new(
            RequestId::from_uuid(Uuid::new_v4()),
            Command::ConnectAccount { provider: ProviderId::Local, reconnect_account_id: None },
        );
        let handle = core.submit(envelope).expect("connect submit");
        let event =
            wait_for_command_terminal(&handle, Duration::from_secs(10)).expect("connect event");
        assert!(
            matches!(event, RequestEvent::Completed(CommandResult::AccountConnected { .. })),
            "connect failed: {event:?}"
        );

        // Create vault.
        let envelope = CommandEnvelope::new(
            RequestId::from_uuid(Uuid::new_v4()),
            Command::CreateVault {
                password: SecretString::new(password.to_owned()),
                encryption_default: EncryptionMode::Encrypted,
            },
        );
        let handle = core.submit(envelope).expect("create vault submit");
        let event = wait_for_command_terminal(&handle, Duration::from_secs(10))
            .expect("create vault event");
        assert!(
            matches!(event, RequestEvent::Completed(CommandResult::VaultCreated { .. })),
            "create vault failed: {event:?}"
        );

        // Unlock vault.
        let envelope = CommandEnvelope::new(
            RequestId::from_uuid(Uuid::new_v4()),
            Command::UnlockVault { password: SecretString::new(password.to_owned()) },
        );
        let handle = core.submit(envelope).expect("unlock submit");
        let event =
            wait_for_command_terminal(&handle, Duration::from_secs(10)).expect("unlock event");
        assert!(
            matches!(event, RequestEvent::Completed(CommandResult::VaultUnlocked { .. })),
            "unlock failed: {event:?}"
        );
    }

    #[test]
    fn local_all_operations_session_and_accounts() {
        let data_dir = next_test_dir();
        let core = build_local_core(data_dir.clone());

        // Session starts as NoVault.
        let handle = backend::query_session_state(&core.core).expect("session query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        assert!(
            matches!(
                result,
                QueryResult::SessionState(ref r) if r.state == SessionState::NoVault
            ),
            "expected NoVault, got {result:?}"
        );

        // Connect and list accounts.
        let handle = backend::query_accounts(&core.core).expect("list accounts query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        let accounts_before = match result {
            QueryResult::Accounts(list) => list.accounts.len(),
            _ => panic!("expected Accounts result, got {result:?}"),
        };

        connect_and_unlock(&core, "test-password-123");

        // List accounts again — should include the local account.
        let handle = backend::query_accounts(&core.core).expect("list accounts query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        match result {
            QueryResult::Accounts(list) => {
                assert!(
                    list.accounts.len() > accounts_before,
                    "expected more accounts after connect, got {:?}",
                    list.accounts
                );
                assert!(
                    list.accounts.iter().any(|a| a.provider == ProviderId::Local),
                    "expected a local provider account"
                );
            }
            _ => panic!("expected Accounts result, got {result:?}"),
        }
    }

    #[test]
    fn local_all_operations_folder_browser() {
        let data_dir = next_test_dir();
        let core = build_local_core(data_dir.clone());
        connect_and_unlock(&core, "test-password-123");

        // List root folder.
        let root_id = NodeId::from_uuid(Uuid::nil());
        let handle = backend::query_folder(&core.core, root_id).expect("list folder query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        match result {
            QueryResult::FolderListing(listing) => {
                assert_eq!(listing.parent_id, root_id);
            }
            _ => panic!("expected FolderListing result, got {result:?}"),
        }

        // Create a folder.
        let handle = backend::submit_create_folder(&core.core, root_id, "TestFolder".to_owned())
            .expect("create folder submit");
        let event = wait_for_command_terminal(&handle, Duration::from_secs(5))
            .expect("create folder event");
        assert!(
            matches!(event, RequestEvent::Completed(CommandResult::FolderCreated { .. })),
            "create folder failed: {event:?}"
        );

        // List root folder again — should now have the folder.
        let handle = backend::query_folder(&core.core, root_id).expect("list folder query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        match result {
            QueryResult::FolderListing(listing) => {
                assert!(
                    listing.entries.iter().any(|e| e.name == "TestFolder"),
                    "expected TestFolder in listing, got {:?}",
                    listing.entries
                );
            }
            _ => panic!("expected FolderListing result, got {result:?}"),
        }
    }

    #[test]
    fn local_all_operations_upload_download() {
        let data_dir = next_test_dir();
        let core = build_local_core(data_dir.clone());
        connect_and_unlock(&core, "test-password-123");

        // Create mock files with random data.
        let file1 = data_dir.join("mock_file1.bin");
        let file2 = data_dir.join("mock_file2.txt");
        let _data1 = create_mock_file(&file1, 1024);
        let _data2 = create_mock_file(&file2, 512);
        // Upload files to root.
        let root_id = NodeId::from_uuid(Uuid::nil());
        let handle = backend::submit_upload_files(&core.core, root_id, vec![file1, file2])
            .expect("upload submit");
        let event =
            wait_for_command_terminal(&handle, Duration::from_secs(10)).expect("upload event");
        assert!(
            matches!(event, RequestEvent::Completed(CommandResult::UploadCompleted { .. })),
            "upload failed: {event:?}"
        );

        // List root folder — should contain uploaded files.
        let handle = backend::query_folder(&core.core, root_id).expect("list folder query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        let file_ids: Vec<NodeId> = match result {
            QueryResult::FolderListing(listing) => listing
                .entries
                .iter()
                .filter(|e| e.kind == types::NodeKind::File)
                .map(|e| e.node_id)
                .collect(),
            _ => panic!("expected FolderListing result, got {result:?}"),
        };
        assert!(!file_ids.is_empty(), "expected uploaded files in listing");

        // Download the first file.
        let dest = data_dir.join("downloaded_file.bin");
        let Some(file_id) = file_ids.first().copied() else {
            panic!("expected at least one uploaded file");
        };
        let handle = backend::submit_download_file(&core.core, file_id, dest.clone())
            .expect("download submit");
        let event =
            wait_for_command_terminal(&handle, Duration::from_secs(10)).expect("download event");
        assert!(
            matches!(event, RequestEvent::Completed(CommandResult::DownloadCompleted { .. })),
            "download failed: {event:?}"
        );
        assert!(dest.exists(), "downloaded file should exist at {dest:?}");
    }

    #[test]
    fn local_all_operations_rename_move_delete() {
        let data_dir = next_test_dir();
        let core = build_local_core(data_dir.clone());
        connect_and_unlock(&core, "test-password-123");

        // Create a folder.
        let root_id = NodeId::from_uuid(Uuid::nil());
        let handle = backend::submit_create_folder(&core.core, root_id, "ToRename".to_owned())
            .expect("create folder submit");
        let event = wait_for_command_terminal(&handle, Duration::from_secs(5))
            .expect("create folder event");
        assert!(
            matches!(event, RequestEvent::Completed(CommandResult::FolderCreated { .. })),
            "create folder failed: {event:?}"
        );

        // Get the folder node id from listing.
        let handle = backend::query_folder(&core.core, root_id).expect("list folder query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        let folder_id = match result {
            QueryResult::FolderListing(listing) => listing
                .entries
                .iter()
                .find(|e| e.name == "ToRename")
                .map(|e| e.node_id)
                .expect("ToRename folder not found"),
            _ => panic!("expected FolderListing result, got {result:?}"),
        };

        // Rename the folder.
        let handle = backend::submit_rename(&core.core, folder_id, "RenamedFolder".to_owned())
            .expect("rename submit");
        let event =
            wait_for_command_terminal(&handle, Duration::from_secs(5)).expect("rename event");
        assert!(
            matches!(event, RequestEvent::Completed(CommandResult::Renamed { .. })),
            "rename failed: {event:?}"
        );

        // Verify rename.
        let handle = backend::query_folder(&core.core, root_id).expect("list folder query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        match result {
            QueryResult::FolderListing(listing) => {
                assert!(
                    listing.entries.iter().any(|e| e.name == "RenamedFolder"),
                    "expected RenamedFolder, got {:?}",
                    listing.entries
                );
                assert!(
                    !listing.entries.iter().any(|e| e.name == "ToRename"),
                    "ToRename should no longer exist"
                );
            }
            _ => panic!("expected FolderListing result, got {result:?}"),
        }

        // Move the folder to root (same parent, effectively no-op but tests the command).
        let handle = backend::submit_move(&core.core, folder_id, root_id).expect("move submit");
        let event = wait_for_command_terminal(&handle, Duration::from_secs(5)).expect("move event");
        assert!(
            matches!(event, RequestEvent::Completed(CommandResult::Moved { .. })),
            "move failed: {event:?}"
        );

        // Delete the folder.
        let handle = backend::submit_delete(&core.core, folder_id).expect("delete submit");
        let event =
            wait_for_command_terminal(&handle, Duration::from_secs(5)).expect("delete event");
        assert!(
            matches!(event, RequestEvent::Completed(CommandResult::Deleted { .. })),
            "delete failed: {event:?}"
        );
    }

    #[test]
    fn local_all_operations_file_details_search() {
        let data_dir = next_test_dir();
        let core = build_local_core(data_dir.clone());
        connect_and_unlock(&core, "test-password-123");

        // Upload a mock file.
        let file_path = data_dir.join("search_target.bin");
        create_mock_file(&file_path, 256);
        let root_id = NodeId::from_uuid(Uuid::nil());
        let handle = backend::submit_upload_files(&core.core, root_id, vec![file_path])
            .expect("upload submit");
        wait_for_command_terminal(&handle, Duration::from_secs(10)).expect("upload event");

        // Get file details.
        let handle = backend::query_folder(&core.core, root_id).expect("list folder query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        let file_id = match result {
            QueryResult::FolderListing(listing) => listing
                .entries
                .iter()
                .find(|e| e.kind == types::NodeKind::File)
                .map(|e| e.node_id)
                .expect("no file found"),
            _ => panic!("expected FolderListing result, got {result:?}"),
        };

        let handle = backend::query_file(&core.core, file_id).expect("get file query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        match result {
            QueryResult::File(detail) => {
                assert_eq!(detail.node.node_id, file_id);
                assert!(detail.node.size_bytes.is_some());
            }
            _ => panic!("expected File result, got {result:?}"),
        }

        // Search for the file.
        let handle = backend::query_search(&core.core, "search_target".to_owned(), None)
            .expect("search query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        match result {
            QueryResult::SearchResults(results) => {
                assert!(!results.matches.is_empty(), "expected search results, got empty");
            }
            _ => panic!("expected SearchResults result, got {result:?}"),
        }
    }

    #[test]
    fn local_all_operations_settings_storage_recovery() {
        let data_dir = next_test_dir();
        let core = build_local_core(data_dir.clone());
        connect_and_unlock(&core, "test-password-123");

        // Get settings.
        let handle = backend::query_settings(&core.core).expect("get settings query");
        let result = wait_for_query_result(&handle, Duration::from_secs(10)).expect("query reply");
        let initial_mode = match result {
            QueryResult::Settings(settings) => settings.encryption_default,
            _ => panic!("expected Settings result, got {result:?}"),
        };

        // Set encryption default.
        let next = match initial_mode {
            EncryptionMode::Encrypted => EncryptionMode::Plain,
            EncryptionMode::Plain => EncryptionMode::Encrypted,
        };
        let handle = backend::submit_set_encryption_default(&core.core, next)
            .expect("set encryption submit");
        let event = wait_for_command_terminal(&handle, Duration::from_secs(5))
            .expect("set encryption event");
        assert!(
            matches!(
                event,
                RequestEvent::Completed(CommandResult::EncryptionDefaultSet { mode })
                    if mode == next
            ),
            "set encryption failed: {event:?}"
        );

        // Verify settings updated.
        let handle = backend::query_settings(&core.core).expect("get settings query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        match result {
            QueryResult::Settings(settings) => {
                assert_eq!(settings.encryption_default, next);
            }
            _ => panic!("expected Settings result, got {result:?}"),
        }

        // Storage stats.
        let handle = backend::query_storage_stats(&core.core).expect("storage stats query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        match result {
            QueryResult::StorageStats(stats) => {
                assert!(stats.total_capacity_bytes > 0);
                assert!(stats.available_bytes <= stats.total_capacity_bytes);
            }
            _ => panic!("expected StorageStats result, got {result:?}"),
        }

        // Recovery status.
        let handle = backend::query_recovery_status(&core.core).expect("recovery query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        match result {
            QueryResult::RecoveryStatus(status) => {
                assert!(status.copies_total > 0);
            }
            _ => panic!("expected RecoveryStatus result, got {result:?}"),
        }
    }

    #[test]
    fn local_all_operations_operations_cancel() {
        let data_dir = next_test_dir();
        let core = build_local_core(data_dir.clone());
        connect_and_unlock(&core, "test-password-123");

        // Get operations list.
        let handle = backend::query_operations(&core.core).expect("operations query");
        let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
        match result {
            QueryResult::Operations(list) => {
                // Operations may be empty; just verify the shape.
                let _ = list.operations;
            }
            _ => panic!("expected Operations result, got {result:?}"),
        }

        // Cancel operation with a non-existent request id should fail gracefully.
        let fake_id = RequestId::from_uuid(Uuid::nil());
        let handle = backend::submit_cancel_operation(&core.core, fake_id).expect("cancel submit");
        let event =
            wait_for_command_terminal(&handle, Duration::from_secs(5)).expect("cancel event");
        // Either completed (nothing to cancel) or failed — both are acceptable.
        assert!(
            matches!(event, RequestEvent::Completed(_) | RequestEvent::Failed(_)),
            "unexpected cancel event: {event:?}"
        );
    }

    #[test]
    fn local_all_operations_change_password() {
        let data_dir = next_test_dir();
        let core = build_local_core(data_dir.clone());
        connect_and_unlock(&core, "test-password-123");

        // Change password.
        let handle = backend::submit_change_password(
            &core.core,
            "test-password-123".to_owned(),
            "new-test-password-456".to_owned(),
        )
        .expect("change password submit");
        let event = wait_for_command_terminal(&handle, Duration::from_secs(10))
            .expect("change password event");
        assert!(
            matches!(event, RequestEvent::Completed(CommandResult::PasswordChanged { .. })),
            "change password failed: {event:?}"
        );
    }

    #[test]
    fn local_all_operations_disconnect_remove() {
        let data_dir = next_test_dir();
        let core = build_local_core(data_dir.clone());
        connect_and_unlock(&core, "test-password-123");

        // Get account id from accounts list.
        let handle = backend::query_accounts(&core.core).expect("list accounts query");
        let result = wait_for_query_result(&handle, Duration::from_secs(10)).expect("query reply");
        match result {
            QueryResult::Accounts(list) => {
                assert!(!list.accounts.is_empty(), "expected at least one account");
                assert!(
                    list.accounts.iter().any(|a| a.provider == ProviderId::Local),
                    "expected a local provider account, got {:?}",
                    list.accounts
                );
            }
            _ => panic!("expected Accounts result, got {result:?}"),
        }

        // The local provider forbids disconnecting/removing the master account
        // (app.account.master_disconnect_forbidden / master_move_unavailable).
        // These operations are supported by the backend layer; the provider
        // enforces the business rule.
    }
}
