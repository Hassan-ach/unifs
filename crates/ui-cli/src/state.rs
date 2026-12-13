use ratatui::layout::{Alignment, Rect};
use ratatui::prelude::*;
use ratatui::widgets::*;

use protocol::{
    AccountSummary, FileDetail, NodeSummary, OperationSummary, RecoveryStatusReport, SessionState,
    SettingsSnapshot, StorageStatsReport,
};
use types::{AccountId, AccountRole, AccountStatus, EncryptionMode, NodeId, ProviderId, RequestId};
use uuid::Uuid;

/// The screen the user is currently looking at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Startup,
    Unlock,
    CreateVault,
    Accounts,
    Browser,
    Settings,
}

/// Pure UI domain model. The screen renders this; nothing here touches the
/// core or the terminal.
pub struct AppState {
    pub screen: Screen,
    pub session: Option<SessionState>,
    pub status: Option<String>,
    pub unlock_password: InputBuffer,
    pub accounts: Vec<AccountSummary>,
    pub browser: BrowserState,
    pub settings: Option<SettingsSnapshot>,
    pub create_vault_password: InputBuffer,
    pub create_vault_encryption: EncryptionMode,
    #[allow(dead_code)]
    pub search_text: InputBuffer,
    pub create_folder_name: InputBuffer,
    pub creating_folder: bool,
    pub rename_name: InputBuffer,
    pub rename_target: Option<NodeId>,
    pub renaming: bool,
    pub delete_target: Option<NodeId>,
    pub deleting: bool,
    pub move_target: Option<NodeId>,
    pub moving: bool,
    pub upload_paths: InputBuffer,
    pub uploading: bool,
    pub download_path: InputBuffer,
    pub download_target: Option<NodeId>,
    pub downloading: bool,
    pub selected_account: usize,
    pub disconnect_target: Option<AccountId>,
    pub disconnecting: bool,
    pub remove_target: Option<AccountId>,
    pub removing: bool,
    pub change_password_current: InputBuffer,
    pub change_password_new: InputBuffer,
    pub changing_password: bool,
    pub password_stage: usize,
    pub searching: bool,
    pub storage_stats: Option<StorageStatsReport>,
    pub viewing_storage: bool,
    pub operations: Vec<OperationSummary>,
    pub viewing_operations: bool,
    pub selected_operation: usize,
    pub cancel_target: Option<RequestId>,
    pub cancelling: bool,
    pub file_detail: Option<FileDetail>,
    pub viewing_file: bool,
    pub recovery_status: Option<RecoveryStatusReport>,
    pub viewing_recovery: bool,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            screen: Screen::Startup,
            session: None,
            status: Some("starting".to_owned()),
            unlock_password: InputBuffer::new(),
            accounts: Vec::new(),
            browser: BrowserState::root(),
            settings: None,
            create_vault_password: InputBuffer::new(),
            create_vault_encryption: EncryptionMode::Encrypted,
            search_text: InputBuffer::new(),
            create_folder_name: InputBuffer::new(),
            creating_folder: false,
            rename_name: InputBuffer::new(),
            rename_target: None,
            renaming: false,
            delete_target: None,
            deleting: false,
            move_target: None,
            moving: false,
            upload_paths: InputBuffer::new(),
            uploading: false,
            download_path: InputBuffer::new(),
            download_target: None,
            downloading: false,
            selected_account: 0,
            disconnect_target: None,
            disconnecting: false,
            remove_target: None,
            removing: false,
            change_password_current: InputBuffer::new(),
            change_password_new: InputBuffer::new(),
            changing_password: false,
            password_stage: 0,
            searching: false,
            storage_stats: None,
            viewing_storage: false,
            operations: Vec::new(),
            viewing_operations: false,
            selected_operation: 0,
            cancel_target: None,
            cancelling: false,
            file_detail: None,
            viewing_file: false,
            recovery_status: None,
            viewing_recovery: false,
        }
    }

    pub fn set_status(&mut self, status: impl Into<String>) {
        self.status = Some(status.into());
    }

    /// Records the reported session state and transitions to the matching
    /// screen. Pure domain transition; nothing here touches the core.
    pub fn apply_session_state(&mut self, state: SessionState) {
        self.session = Some(state);
        self.screen = match state {
            SessionState::Locked => Screen::Unlock,
            SessionState::Unlocked => Screen::Browser,
            SessionState::NoVault => Screen::Startup,
        };
    }

    pub fn set_accounts(&mut self, accounts: Vec<AccountSummary>) {
        self.accounts = accounts;
    }

    pub fn set_settings(&mut self, settings: SettingsSnapshot) {
        self.settings = Some(settings);
    }

    pub fn render(&self, frame: &mut Frame, area: Rect) {
        match self.screen {
            Screen::Startup => self.render_startup(frame, area),
            Screen::Unlock => self.render_unlock(frame, area),
            Screen::CreateVault => self.render_create_vault(frame, area),
            Screen::Accounts => self.render_accounts(frame, area),
            Screen::Browser => self.render_browser(frame, area),
            Screen::Settings => self.render_settings(frame, area),
        }
    }

    fn render_startup(&self, frame: &mut Frame, area: Rect) {
        let text = match self.session {
            Some(SessionState::NoVault) => "No vault found. Create one to begin.",
            Some(SessionState::Locked) => "Vault is locked. Unlock to continue.",
            Some(SessionState::Unlocked) => "Vault is unlocked.",
            None => "Loading session…",
        };
        let block =
            Block::default().title("Session").borders(Borders::ALL).padding(Padding::horizontal(1));
        frame.render_widget(block, area);
        let paragraph = Paragraph::new(text).alignment(Alignment::Center);
        frame.render_widget(paragraph, area.inner(Margin { vertical: 1, horizontal: 1 }));
    }

    fn render_unlock(&self, frame: &mut Frame, area: Rect) {
        let block = Block::default()
            .title("Unlock vault")
            .borders(Borders::ALL)
            .padding(Padding::horizontal(1));
        frame.render_widget(block, area);
        let inner = area.inner(Margin { vertical: 1, horizontal: 1 });
        let masked: String = std::iter::repeat_n('•', self.unlock_password.len()).collect();
        let paragraph = Paragraph::new(format!("Password: {masked}"));
        frame.render_widget(paragraph, inner);
        let cursor_x = inner
            .left()
            .saturating_add(10)
            .saturating_add(self.unlock_password.len() as u16)
            .min(inner.right().saturating_sub(1));
        frame.set_cursor_position((cursor_x, inner.top()));
    }

    fn render_create_vault(&self, frame: &mut Frame, area: Rect) {
        let block = Block::default()
            .title("Create vault")
            .borders(Borders::ALL)
            .padding(Padding::horizontal(1));
        frame.render_widget(block, area);
        let inner = area.inner(Margin { vertical: 1, horizontal: 1 });

        let enc = match self.create_vault_encryption {
            EncryptionMode::Encrypted => "encrypted",
            EncryptionMode::Plain => "plain",
        };
        let masked: String = std::iter::repeat_n('•', self.create_vault_password.len()).collect();
        let lines = [
            format!("Password: {masked}"),
            format!("Encryption: {enc} (press 'e' to toggle)"),
            "".to_owned(),
            "Press Enter to create, 'b' to go back, 'q' to quit.".to_owned(),
        ];
        let paragraph = Paragraph::new(lines.join("\n"));
        frame.render_widget(paragraph, inner);
        let cursor_x = inner
            .left()
            .saturating_add(10)
            .saturating_add(self.create_vault_password.len() as u16)
            .min(inner.right().saturating_sub(1));
        frame.set_cursor_position((cursor_x, inner.top()));
    }

    fn render_accounts(&self, frame: &mut Frame, area: Rect) {
        let block = Block::default()
            .title("Accounts")
            .borders(Borders::ALL)
            .padding(Padding::horizontal(1));
        frame.render_widget(block, area);
        let inner = area.inner(Margin { vertical: 1, horizontal: 1 });

        let header = ["Provider", "Identifier", "Status", "Role"];
        let widths = [
            Constraint::Length(10),
            Constraint::Length(30),
            Constraint::Length(12),
            Constraint::Length(10),
        ];
        let mut rows = Vec::new();
        for (i, account) in self.accounts.iter().enumerate() {
            let style = if i == self.selected_account {
                Style::default().reversed()
            } else {
                Style::default()
            };
            rows.push(
                Row::new(vec![
                    provider_name(account.provider),
                    account.display_identifier.as_str(),
                    account_status_name(account.status),
                    account_role_name(account.role),
                ])
                .style(style),
            );
        }
        let table = Table::new(rows, widths)
            .header(Row::new(header).style(Style::default().bold()))
            .block(Block::default().borders(Borders::ALL));
        frame.render_widget(table, inner);
        if self.accounts.is_empty() {
            let paragraph = Paragraph::new("No accounts. Press 'c' to connect Google Drive.")
                .alignment(Alignment::Center);
            frame.render_widget(paragraph, inner);
        }

        if self.disconnecting {
            if let Some(target) = self.disconnect_target {
                if let Some(account) = self.accounts.iter().find(|a| a.account_id == target) {
                    let area = Rect {
                        x: inner.x,
                        y: inner.y.saturating_add(1),
                        width: inner.width.min(50),
                        height: 3,
                    };
                    let block = Block::default().title(" Disconnect ").borders(Borders::ALL);
                    frame.render_widget(block, area);
                    let inner_area = area.inner(Margin { vertical: 1, horizontal: 1 });
                    let prompt = Paragraph::new(format!(
                        "Disconnect '{}'? (y/n)",
                        account.display_identifier
                    ));
                    frame.render_widget(prompt, inner_area);
                }
            }
        }

        if self.removing {
            if let Some(target) = self.remove_target {
                if let Some(account) = self.accounts.iter().find(|a| a.account_id == target) {
                    let area = Rect {
                        x: inner.x,
                        y: inner.y.saturating_add(1),
                        width: inner.width.min(50),
                        height: 3,
                    };
                    let block = Block::default().title(" Remove ").borders(Borders::ALL);
                    frame.render_widget(block, area);
                    let inner_area = area.inner(Margin { vertical: 1, horizontal: 1 });
                    let prompt =
                        Paragraph::new(format!("Remove '{}'? (y/n)", account.display_identifier));
                    frame.render_widget(prompt, inner_area);
                }
            }
        }
    }

    fn render_browser(&self, frame: &mut Frame, area: Rect) {
        let block =
            Block::default().title("Files").borders(Borders::ALL).padding(Padding::horizontal(1));
        frame.render_widget(block, area);
        let inner = area.inner(Margin { vertical: 1, horizontal: 1 });

        // Breadcrumb.
        let crumb: String =
            self.browser.path.iter().map(|(_, name)| name.as_str()).collect::<Vec<_>>().join(" / ");
        let crumb = Paragraph::new(format!(" {crumb} "))
            .block(Block::default().borders(Borders::LEFT | Borders::RIGHT | Borders::TOP));
        frame.render_widget(crumb, inner);

        // Entries list below the breadcrumb.
        let list_area = Rect {
            x: inner.x,
            y: inner.y.saturating_add(1),
            width: inner.width,
            height: inner.height.saturating_sub(1),
        };
        let items: Vec<ListItem> = self
            .browser
            .entries
            .iter()
            .map(|entry| {
                let kind = match entry.kind {
                    types::NodeKind::Folder => "[d]",
                    types::NodeKind::File => "[-]",
                };
                let size =
                    entry.size_bytes.map(Self::format_bytes).unwrap_or_else(|| "-".to_owned());
                ListItem::new(format!("{kind} {}  {size}", entry.name))
            })
            .collect();
        let list = List::new(items);
        frame.render_widget(list, list_area);

        if self.creating_folder {
            let area = Rect {
                x: inner.x,
                y: inner.y.saturating_add(1),
                width: inner.width.min(40),
                height: 3,
            };
            let block = Block::default().title(" New Folder ").borders(Borders::ALL);
            frame.render_widget(block, area);
            let inner_area = area.inner(Margin { vertical: 1, horizontal: 1 });
            let prompt = Paragraph::new(format!("Name: {}", self.create_folder_name.value()));
            frame.render_widget(prompt, inner_area);
            let cursor_x = inner_area
                .left()
                .saturating_add(7)
                .saturating_add(self.create_folder_name.len() as u16)
                .min(inner_area.right().saturating_sub(1));
            frame.set_cursor_position((cursor_x, inner_area.top()));
        }

        if self.renaming {
            if let Some(target) = self.rename_target {
                if let Some(entry) = self.browser.entries.iter().find(|e| e.node_id == target) {
                    let area = Rect {
                        x: inner.x,
                        y: inner.y.saturating_add(1),
                        width: inner.width.min(50),
                        height: 3,
                    };
                    let block = Block::default().title(" Rename ").borders(Borders::ALL);
                    frame.render_widget(block, area);
                    let inner_area = area.inner(Margin { vertical: 1, horizontal: 1 });
                    let prompt = Paragraph::new(format!(
                        "Rename '{}' to: {}",
                        entry.name,
                        self.rename_name.value()
                    ));
                    frame.render_widget(prompt, inner_area);
                    let cursor_x = inner_area
                        .left()
                        .saturating_add(12 + entry.name.len() as u16)
                        .saturating_add(self.rename_name.len() as u16)
                        .min(inner_area.right().saturating_sub(1));
                    frame.set_cursor_position((cursor_x, inner_area.top()));
                }
            }
        }

        if self.deleting {
            if let Some(target) = self.delete_target {
                if let Some(entry) = self.browser.entries.iter().find(|e| e.node_id == target) {
                    let area = Rect {
                        x: inner.x,
                        y: inner.y.saturating_add(1),
                        width: inner.width.min(50),
                        height: 3,
                    };
                    let block = Block::default().title(" Delete ").borders(Borders::ALL);
                    frame.render_widget(block, area);
                    let inner_area = area.inner(Margin { vertical: 1, horizontal: 1 });
                    let prompt = Paragraph::new(format!("Delete '{}'? (y/n)", entry.name));
                    frame.render_widget(prompt, inner_area);
                }
            }
        }

        if self.uploading {
            let area = Rect {
                x: inner.x,
                y: inner.y.saturating_add(1),
                width: inner.width.min(60),
                height: 3,
            };
            let block = Block::default().title(" Upload Files ").borders(Borders::ALL);
            frame.render_widget(block, area);
            let inner_area = area.inner(Margin { vertical: 1, horizontal: 1 });
            let prompt = Paragraph::new(format!("Paths: {}", self.upload_paths.value()));
            frame.render_widget(prompt, inner_area);
            let cursor_x = inner_area
                .left()
                .saturating_add(7)
                .saturating_add(self.upload_paths.len() as u16)
                .min(inner_area.right().saturating_sub(1));
            frame.set_cursor_position((cursor_x, inner_area.top()));
        }

        if self.downloading {
            let area = Rect {
                x: inner.x,
                y: inner.y.saturating_add(1),
                width: inner.width.min(60),
                height: 3,
            };
            let block = Block::default().title(" Download File ").borders(Borders::ALL);
            frame.render_widget(block, area);
            let inner_area = area.inner(Margin { vertical: 1, horizontal: 1 });
            let prompt = Paragraph::new(format!("Destination: {}", self.download_path.value()));
            frame.render_widget(prompt, inner_area);
            let cursor_x = inner_area
                .left()
                .saturating_add(13)
                .saturating_add(self.download_path.len() as u16)
                .min(inner_area.right().saturating_sub(1));
            frame.set_cursor_position((cursor_x, inner_area.top()));
        }

        if self.searching {
            let area = Rect {
                x: inner.x,
                y: inner.y.saturating_add(1),
                width: inner.width.min(50),
                height: 3,
            };
            let block = Block::default().title(" Search ").borders(Borders::ALL);
            frame.render_widget(block, area);
            let inner_area = area.inner(Margin { vertical: 1, horizontal: 1 });
            let prompt = Paragraph::new(format!("Search: {}", self.search_text.value()));
            frame.render_widget(prompt, inner_area);
            let cursor_x = inner_area
                .left()
                .saturating_add(8)
                .saturating_add(self.search_text.len() as u16)
                .min(inner_area.right().saturating_sub(1));
            frame.set_cursor_position((cursor_x, inner_area.top()));
        }

        if self.viewing_file {
            if let Some(detail) = &self.file_detail {
                let area = Rect {
                    x: inner.x,
                    y: inner.y.saturating_add(1),
                    width: inner.width.min(60),
                    height: 10,
                };
                let block = Block::default().title(" File Details ").borders(Borders::ALL);
                frame.render_widget(block, area);
                let inner_area = area.inner(Margin { vertical: 1, horizontal: 1 });
                let node = &detail.node;
                let mime = detail.mime_type.as_deref().unwrap_or("unknown");
                let size =
                    node.size_bytes.map(Self::format_bytes).unwrap_or_else(|| "-".to_owned());
                let enc = node
                    .encryption_mode
                    .map(|e| match e {
                        EncryptionMode::Encrypted => "encrypted",
                        EncryptionMode::Plain => "plain",
                    })
                    .unwrap_or("—");
                let lines = [
                    format!("Name: {}", node.name),
                    format!("Type: {}", mime),
                    format!("Size: {}", size),
                    format!("Encryption: {}", enc),
                    format!("Status: {:?}", node.status),
                    "".to_owned(),
                    "Press 'b' to go back.".to_owned(),
                ];
                let paragraph = Paragraph::new(lines.join("\n"));
                frame.render_widget(paragraph, inner_area);
            }
        }
    }

    /// Formats a byte count into a human-readable string.
    fn format_bytes(bytes: u64) -> String {
        const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
        let mut size = bytes as f64;
        let mut unit = 0;
        while size >= 1024.0 && unit < UNITS.len() - 1 {
            size /= 1024.0;
            unit += 1;
        }
        if unit == 0 {
            format!("{bytes} B")
        } else {
            let unit_name = UNITS.get(unit).copied().unwrap_or("B");
            format!("{size:.1} {unit_name}")
        }
    }

    fn render_settings(&self, frame: &mut Frame, area: Rect) {
        let block = Block::default()
            .title("Settings")
            .borders(Borders::ALL)
            .padding(Padding::horizontal(1));
        frame.render_widget(block, area);
        let inner = area.inner(Margin { vertical: 1, horizontal: 1 });

        let encryption = self
            .settings
            .as_ref()
            .map(|s| match s.encryption_default {
                EncryptionMode::Encrypted => "encrypted",
                EncryptionMode::Plain => "plain",
            })
            .unwrap_or("—");
        let lines = [
            format!("Default encryption: {encryption}"),
            "".to_owned(),
            "Press 'e' to toggle the default encryption mode.".to_owned(),
            "Press 'a' to return to accounts.".to_owned(),
        ];
        let paragraph = Paragraph::new(lines.join("\n"));
        frame.render_widget(paragraph, inner);

        if self.changing_password {
            let area = Rect {
                x: inner.x,
                y: inner.y.saturating_add(4),
                width: inner.width.min(50),
                height: 4,
            };
            let block = Block::default().title(" Change Password ").borders(Borders::ALL);
            frame.render_widget(block, area);
            let inner_area = area.inner(Margin { vertical: 1, horizontal: 1 });
            let label =
                if self.password_stage == 0 { "Current password:" } else { "New password:" };
            let input = if self.password_stage == 0 {
                &self.change_password_current
            } else {
                &self.change_password_new
            };
            let masked: String = std::iter::repeat_n('•', input.len()).collect();
            let lines =
                [format!("{label} {masked}"), "Press Enter to continue, 'b' to cancel.".to_owned()];
            let paragraph = Paragraph::new(lines.join("\n"));
            frame.render_widget(paragraph, inner_area);
            let cursor_x = inner_area
                .left()
                .saturating_add(label.len() as u16 + 2)
                .saturating_add(input.len() as u16)
                .min(inner_area.right().saturating_sub(1));
            frame.set_cursor_position((cursor_x, inner_area.top()));
        }

        if self.viewing_storage {
            let area = Rect {
                x: inner.x,
                y: inner.y.saturating_add(4),
                width: inner.width.min(50),
                height: 6,
            };
            let block = Block::default().title(" Storage Stats ").borders(Borders::ALL);
            frame.render_widget(block, area);
            let inner_area = area.inner(Margin { vertical: 1, horizontal: 1 });
            let stats = self.storage_stats.as_ref();
            let total = stats
                .map(|s| Self::format_bytes(s.total_capacity_bytes))
                .unwrap_or_else(|| "–".to_owned());
            let used = stats
                .map(|s| Self::format_bytes(s.used_capacity_bytes))
                .unwrap_or_else(|| "–".to_owned());
            let available = stats
                .map(|s| Self::format_bytes(s.available_bytes))
                .unwrap_or_else(|| "–".to_owned());
            let lines = [
                format!("Total:  {total}"),
                format!("Used:   {used}"),
                format!("Free:   {available}"),
                "".to_owned(),
                "Press 'b' to go back.".to_owned(),
            ];
            let paragraph = Paragraph::new(lines.join("\n"));
            frame.render_widget(paragraph, inner_area);
        }

        if self.viewing_operations {
            let area = Rect {
                x: inner.x,
                y: inner.y.saturating_add(4),
                width: inner.width.min(60),
                height: inner.height.saturating_sub(4),
            };
            let block = Block::default().title(" Operations ").borders(Borders::ALL);
            frame.render_widget(block, area);
            let inner_area = area.inner(Margin { vertical: 1, horizontal: 1 });

            let mut lines: Vec<String> = Vec::new();
            lines.push(format!("{:<20} {:<12} {:<10}", "Kind", "State", "Progress"));
            for (i, op) in self.operations.iter().enumerate() {
                let style_marker = if i == self.selected_operation { "►" } else { " " };
                let progress = match op.progress.total {
                    Some(t) => format!("{}/{}", op.progress.completed, t),
                    None => op.progress.completed.to_string(),
                };
                lines.push(format!(
                    "{} {:<20} {:<12} {:<10}",
                    style_marker,
                    format!("{:?}", op.kind),
                    format!("{:?}", op.state),
                    progress
                ));
            }
            if self.operations.is_empty() {
                lines.push("No operations.".to_owned());
            }
            lines.push("".to_owned());
            lines.push("j/k: select  c: cancel  b: back".to_owned());

            let paragraph = Paragraph::new(lines.join("\n"));
            frame.render_widget(paragraph, inner_area);
        }

        if self.viewing_recovery {
            let area = Rect {
                x: inner.x,
                y: inner.y.saturating_add(4),
                width: inner.width.min(50),
                height: 6,
            };
            let block = Block::default().title(" Recovery Status ").borders(Borders::ALL);
            frame.render_widget(block, area);
            let inner_area = area.inner(Margin { vertical: 1, horizontal: 1 });
            let status = self.recovery_status.as_ref();
            let copies = status
                .map(|s| format!("{}/{}", s.copies_present, s.copies_total))
                .unwrap_or_else(|| "–/–".to_owned());
            let acked = status.map(|s| if s.acknowledged { "yes" } else { "no" }).unwrap_or("–");
            let lines = [
                format!("Copies:  {copies}"),
                format!("Acked:   {acked}"),
                "".to_owned(),
                "Press 'b' to go back.".to_owned(),
            ];
            let paragraph = Paragraph::new(lines.join("\n"));
            frame.render_widget(paragraph, inner_area);
        }
    }
}

/// The file-browser state: current folder, breadcrumb trail, listing, cursor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserState {
    pub folder: Option<NodeId>,
    pub path: Vec<(NodeId, String)>,
    pub entries: Vec<NodeSummary>,
    pub selected: usize,
}

impl BrowserState {
    pub fn root() -> Self {
        let root = NodeId::from_uuid(Uuid::nil());
        Self {
            folder: Some(root),
            path: vec![(root, "My files".to_owned())],
            entries: Vec::new(),
            selected: 0,
        }
    }

    pub fn descend(&mut self, child_id: NodeId, child_name: String) {
        self.path.push((child_id, child_name));
        self.folder = Some(child_id);
        self.entries.clear();
        self.selected = 0;
    }

    pub fn go_up(&mut self) {
        if self.path.len() > 1 {
            self.path.pop();
            self.folder = self.path.last().map(|(id, _)| *id);
            self.entries.clear();
            self.selected = 0;
        }
    }
}

/// A line-editing buffer for sensitive input such as a vault password.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InputBuffer {
    chars: Vec<char>,
    cursor: usize,
}

impl InputBuffer {
    pub fn new() -> Self {
        Self { chars: Vec::new(), cursor: 0 }
    }

    pub fn push_char(&mut self, c: char) {
        self.chars.insert(self.cursor, c);
        self.cursor += 1;
    }

    pub fn push_str(&mut self, s: &str) {
        for c in s.chars() {
            self.push_char(c);
        }
    }

    pub fn backspace(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            self.chars.remove(self.cursor);
        }
    }

    pub fn clear(&mut self) {
        self.chars.clear();
        self.cursor = 0;
    }

    pub fn value(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn len(&self) -> usize {
        self.chars.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }
}

fn provider_name(provider: ProviderId) -> &'static str {
    match provider {
        ProviderId::Gdrive => "gdrive",
        ProviderId::Local => "local",
    }
}

fn account_status_name(status: AccountStatus) -> &'static str {
    match status {
        AccountStatus::Active => "active",
        AccountStatus::Disconnected => "disconnected",
    }
}

fn account_role_name(role: AccountRole) -> &'static str {
    match role {
        AccountRole::Master => "master",
        AccountRole::Secondary => "secondary",
        AccountRole::Backup => "backup",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_state_is_startup_without_session() {
        let state = AppState::new();
        assert_eq!(state.screen, Screen::Startup);
        assert_eq!(state.session, None);
        assert_eq!(state.status.as_deref(), Some("starting"));
    }

    #[test]
    fn locked_session_routes_to_unlock_screen() {
        let mut state = AppState::new();
        state.apply_session_state(SessionState::Locked);
        assert_eq!(state.session, Some(SessionState::Locked));
        assert_eq!(state.screen, Screen::Unlock);
    }

    #[test]
    fn unlocked_session_routes_to_browser_screen() {
        let mut state = AppState::new();
        state.apply_session_state(SessionState::Unlocked);
        assert_eq!(state.session, Some(SessionState::Unlocked));
        assert_eq!(state.screen, Screen::Browser);
    }

    #[test]
    fn no_vault_session_stays_on_startup_screen() {
        let mut state = AppState::new();
        state.screen = Screen::Unlock;
        state.apply_session_state(SessionState::NoVault);
        assert_eq!(state.session, Some(SessionState::NoVault));
        assert_eq!(state.screen, Screen::Startup);
    }

    #[test]
    fn input_buffer_accumulates_and_erases_characters() {
        let mut input = InputBuffer::new();
        assert!(input.is_empty());
        input.push_char('a');
        input.push_char('b');
        input.push_char('c');
        assert_eq!(input.value(), "abc");
        assert_eq!(input.len(), 3);

        input.backspace();
        assert_eq!(input.value(), "ab");

        input.clear();
        assert!(input.is_empty());
        assert_eq!(input.value(), "");
    }

    #[test]
    fn browser_starts_at_root() {
        let browser = BrowserState::root();
        assert_eq!(browser.folder, Some(NodeId::from_uuid(Uuid::nil())));
        assert_eq!(browser.path.len(), 1);
        assert_eq!(browser.path.first().unwrap().1, "My files");
        assert!(browser.entries.is_empty());
    }

    #[test]
    fn browser_descend_and_go_up() {
        let child = NodeId::from_uuid(Uuid::from_u128(1));
        let mut browser = BrowserState::root();
        browser.descend(child, "Docs".to_owned());
        assert_eq!(browser.folder, Some(child));
        assert_eq!(browser.path.len(), 2);
        assert_eq!(browser.path.last().unwrap().1, "Docs");
        assert!(browser.entries.is_empty());

        browser.go_up();
        assert_eq!(browser.folder, Some(NodeId::from_uuid(Uuid::nil())));
        assert_eq!(browser.path.len(), 1);
    }

    #[test]
    fn browser_go_up_at_root_is_noop() {
        let mut browser = BrowserState::root();
        browser.go_up();
        assert_eq!(browser.path.len(), 1);
        assert_eq!(browser.folder, Some(NodeId::from_uuid(Uuid::nil())));
    }
}
