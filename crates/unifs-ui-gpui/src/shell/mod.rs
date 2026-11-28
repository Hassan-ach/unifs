use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::component::{
    alert::Alert,
    breadcrumb::{Breadcrumb, BreadcrumbItem},
    button::{Button, ButtonVariants as _},
    clipboard::Clipboard,
    h_flex,
    input::{Input, InputContentType, InputEvent, InputState},
    label::Label,
    sidebar::{Sidebar, SidebarMenu, SidebarMenuItem},
    spinner::Spinner,
    status_bar::StatusBar,
    switch::Switch,
    table::{DataTable, TableEvent, TableState},
    v_flex, ActiveTheme as _, Disableable as _, Icon, WindowExt as _,
};
use gpui_kit::{
    assets::IconName, div, AppContext as _, Context, Focusable as _, InteractiveElement as _,
    IntoElement, Menu, MenuItem, ParentElement, Render, SharedString, Styled, Subscription, Task,
    TestSupportExt as _, Window,
};
use unifs_protocol::{
    Command, CommandResult, CoreHandle, GlobalEvent, ProtocolError, Query, QueryResult,
    RequestEvent, SecretString,
};
use unifs_types::{EncryptionMode, ProviderId, RequestId, Timestamp};

use crate::boot::{self, BootModel, BootSurface};
use crate::catalog;
use crate::dashboard::{self, Dashboard};
use crate::files::{root_id, Files, FilesDelegate};
use crate::onboarding::{CreateVault, Onboarding};
use crate::ports::UiPorts;
use crate::recovery_keys::RecoveryKeys;
use crate::state::{Bus, Failure, SyncModel};
use crate::unlock::Unlock;

gpui_kit::actions!(
    unifs_ui,
    [
        Quit,
        About,
        ShowDashboard,
        ShowFiles,
        ShowAccounts,
        ShowSecurity,
        ShowSettings,
        Search,
        NewFolder,
        RenameSelected,
        DeleteSelected
    ]
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Destination {
    Dashboard,
    Files,
    Accounts,
    Security,
    Settings,
}

impl Destination {
    fn title(self) -> &'static str {
        match self {
            Self::Dashboard => "Dashboard",
            Self::Files => "Files",
            Self::Accounts => "Accounts",
            Self::Security => "Security",
            Self::Settings => "Settings",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::Dashboard => IconName::LayoutDashboard,
            Self::Files => IconName::FolderClosed,
            Self::Accounts => IconName::Users,
            Self::Security => IconName::ShieldCheck,
            Self::Settings => IconName::Settings,
        }
    }

    fn element_id(self) -> &'static str {
        match self {
            Self::Dashboard => "destination-dashboard",
            Self::Files => "destination-files",
            Self::Accounts => "destination-accounts",
            Self::Security => "destination-security",
            Self::Settings => "destination-settings",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Intent {
    ConnectAccount,
    CreateVault,
    ConfirmRecoveryKeys,
    Unlock,
    ConnectMoreAccount,
    DisconnectAccount(unifs_types::AccountId),
    RemoveAccount(unifs_types::AccountId),
    SetEncryption(EncryptionMode),
}

pub struct Workspace {
    bus: Bus,
    ports: UiPorts,
    boot: BootModel,
    onboarding: Onboarding,
    create: Option<CreateVault>,
    recovery: Option<RecoveryKeys>,
    recovery_dialog_open: bool,
    recovery_close_requested: bool,
    unlock: Unlock,
    unlock_focus_pending: bool,
    unlock_clear_pending: bool,
    destination: Destination,
    sync: SyncModel,
    recovery_present: Option<(u8, u8)>,
    dashboard: Dashboard,
    accounts_failure: Option<Failure>,
    settings_failure: Option<Failure>,
    session_vault: Option<unifs_types::VaultId>,
    session_method: Option<unifs_protocol::UnlockMethod>,
    envelope_revision: Option<unifs_types::EnvelopeRevision>,
    files: Files,
    files_table: gpui_kit::Entity<TableState<FilesDelegate>>,
    files_loaded: bool,
    search: gpui_kit::Entity<InputState>,
    focus_handle: gpui_kit::FocusHandle,
    focus_pending: bool,
    _subscriptions: Vec<Subscription>,
    intents: HashMap<RequestId, Intent>,
    tasks: Vec<Task<()>>,
}

impl Workspace {
    pub fn new(
        core: CoreHandle,
        ports: UiPorts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let unlock_password = cx.new(|cx| InputState::new(window, cx).placeholder("Password"));
        let unlock = Unlock::new(unlock_password);
        let subscription = {
            let password = unlock.password.clone();
            cx.subscribe_in(&password, window, |this, _, event, _window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit_unlock(cx);
                }
            })
        };
        let files_table =
            cx.new(|cx| TableState::new(FilesDelegate::new(), window, cx).row_selectable(true));
        let files_subscription = cx.subscribe(&files_table, |this, _, event, cx| {
            this.on_table_event(event, cx);
        });
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search files"));
        let search_subscription = {
            let search = search.clone();
            cx.subscribe_in(&search, window, |this, _, event, _window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit_search(cx);
                }
            })
        };
        cx.bind_keys([
            gpui_kit::KeyBinding::new("ctrl-q", Quit, None),
            gpui_kit::KeyBinding::new("ctrl-f", Search, None),
            gpui_kit::KeyBinding::new("f2", RenameSelected, None),
            gpui_kit::KeyBinding::new("delete", DeleteSelected, None),
            gpui_kit::KeyBinding::new("ctrl-shift-n", NewFolder, None),
        ]);
        cx.set_menus(menus());
        let focus_handle = cx.focus_handle();
        let mut workspace = Self {
            bus: Bus::new(core, Arc::clone(ports.identifiers())),
            ports,
            boot: BootModel::default(),
            onboarding: Onboarding::default(),
            create: None,
            recovery: None,
            recovery_dialog_open: false,
            recovery_close_requested: false,
            unlock,
            unlock_focus_pending: false,
            unlock_clear_pending: false,
            destination: Destination::Dashboard,
            sync: SyncModel::default(),
            recovery_present: None,
            dashboard: Dashboard::default(),
            accounts_failure: None,
            settings_failure: None,
            session_vault: None,
            session_method: None,
            envelope_revision: None,
            files: Files::default(),
            files_table,
            files_loaded: false,
            search,
            focus_handle,
            focus_pending: true,
            _subscriptions: vec![subscription, files_subscription, search_subscription],
            intents: HashMap::new(),
            tasks: Vec::new(),
        };
        workspace.start_boot(cx);
        workspace.start_events(cx);
        workspace
    }

    pub fn ports(&self) -> &UiPorts {
        &self.ports
    }

    pub fn onboarding_failure(&self) -> Option<&Failure> {
        self.onboarding.failure()
    }

    pub fn surface(&self) -> BootSurface {
        self.boot.surface()
    }

    fn start_boot(&mut self, cx: &mut Context<Self>) {
        self.boot.begin();
        let bus = self.bus.clone();
        let task = cx.spawn(async move |this, cx| {
            let loaded = boot::load(&bus).await;
            let _ = this.update(cx, |this, cx| {
                this.apply_boot(loaded, cx);
            });
        });
        self.tasks.push(task);
    }

    fn apply_boot(
        &mut self,
        loaded: Result<boot::BootData, crate::state::Failure>,
        cx: &mut Context<Self>,
    ) {
        match loaded {
            Ok(data) => {
                self.boot.set_session(data.session);
                self.boot.set_accounts(data.accounts);
                if data.session == unifs_protocol::SessionState::Locked {
                    self.unlock_focus_pending = true;
                }
                if data.session == unifs_protocol::SessionState::Unlocked {
                    self.load_dashboard(cx);
                }
            }
            Err(failure) => self.boot.fail(failure),
        }
        cx.notify();
    }

    fn load_dashboard(&mut self, cx: &mut Context<Self>) {
        let bus = self.bus.clone();
        let task = cx.spawn(async move |this, cx| {
            let stats = boot::query(&bus, unifs_protocol::Query::GetStorageStats).await;
            let recovery = boot::query(&bus, unifs_protocol::Query::GetRecoveryStatus).await;
            let settings = boot::query(&bus, unifs_protocol::Query::GetSettings).await;
            let _ = this.update(cx, |this, cx| {
                this.apply_dashboard(stats, recovery, settings, cx);
            });
        });
        self.tasks.push(task);
    }

    fn apply_dashboard(
        &mut self,
        stats: Result<unifs_protocol::QueryResult, Failure>,
        recovery: Result<unifs_protocol::QueryResult, Failure>,
        settings: Result<unifs_protocol::QueryResult, Failure>,
        cx: &mut Context<Self>,
    ) {
        let unexpected = || Failure::protocol(ProtocolError::QueryStreamClosed);
        let mut failure = None;
        match stats {
            Ok(unifs_protocol::QueryResult::StorageStats(report)) => {
                self.dashboard.stats = Some(report);
            }
            Ok(_) => failure = Some(unexpected()),
            Err(error) => failure = Some(error),
        }
        match recovery {
            Ok(unifs_protocol::QueryResult::RecoveryStatus(report)) => {
                self.dashboard.copies = Some((report.copies_present, report.copies_total));
            }
            Ok(_) => failure = failure.or_else(|| Some(unexpected())),
            Err(error) => failure = failure.or(Some(error)),
        }
        match settings {
            Ok(unifs_protocol::QueryResult::Settings(snapshot)) => {
                self.dashboard.encryption = Some(snapshot.encryption_default);
            }
            Ok(_) => failure = failure.or_else(|| Some(unexpected())),
            Err(error) => failure = failure.or(Some(error)),
        }
        self.dashboard.failure = failure;
        cx.notify();
    }

    fn ensure_files(&mut self, cx: &mut Context<Self>) {
        if !self.files_loaded {
            self.files_loaded = true;
            match root_id() {
                Ok(root) => {
                    self.files.folder = Some(root);
                    self.load_folder(root, Vec::new(), cx);
                }
                Err(_) => {
                    self.files.failure = Some(Failure::protocol(ProtocolError::QueryStreamClosed));
                }
            }
        }
    }

    fn load_folder(
        &mut self,
        folder: unifs_types::NodeId,
        path: Vec<(unifs_types::NodeId, String)>,
        cx: &mut Context<Self>,
    ) {
        self.files.folder = Some(folder);
        self.files.path = path;
        self.files.query_text = None;
        self.files.loading = true;
        self.files.failure = None;
        self.refresh_files_table(cx);
        let bus = self.bus.clone();
        let task = cx.spawn(async move |this, cx| {
            let reply = boot::query(&bus, Query::ListFolder { parent_id: folder }).await;
            let thumbs = fetch_thumbnails(&bus, &reply).await;
            let _ = this.update(cx, |this, cx| this.apply_entries(reply, thumbs, cx));
        });
        self.tasks.push(task);
        cx.notify();
    }

    fn submit_search(&mut self, cx: &mut Context<Self>) {
        let text = self.search.read(cx).value().trim().to_owned();
        if text.is_empty() {
            if let Some(folder) = self.files.folder {
                let path = self.files.path.clone();
                self.load_folder(folder, path, cx);
            }
            return;
        }
        self.files.loading = true;
        self.files.failure = None;
        self.files.query_text = Some(text.clone());
        let bus = self.bus.clone();
        let task = cx.spawn(async move |this, cx| {
            let reply = boot::query(&bus, Query::Search { text, limit: Some(200) }).await;
            let thumbs = fetch_thumbnails(&bus, &reply).await;
            let _ = this.update(cx, |this, cx| this.apply_entries(reply, thumbs, cx));
        });
        self.tasks.push(task);
        cx.notify();
    }

    fn apply_entries(
        &mut self,
        reply: Result<QueryResult, Failure>,
        thumbs: Vec<(unifs_types::NodeId, Vec<u8>)>,
        cx: &mut Context<Self>,
    ) {
        self.files.loading = false;
        match reply {
            Ok(QueryResult::FolderListing(listing)) => {
                self.files.entries = listing.entries;
                self.files.failure = None;
            }
            Ok(QueryResult::SearchResults(results)) => {
                self.files.entries = results.matches;
                self.files.failure = None;
            }
            Ok(_) => {
                self.files.failure = Some(Failure::protocol(ProtocolError::QueryStreamClosed));
            }
            Err(failure) => self.files.failure = Some(failure),
        }
        for (node_id, bytes) in thumbs {
            self.files.thumbs.insert(
                node_id,
                std::sync::Arc::new(gpui_kit::Image::from_bytes(
                    gpui_kit::ImageFormat::Jpeg,
                    bytes,
                )),
            );
        }
        self.refresh_files_table(cx);
        cx.notify();
    }

    fn refresh_files_table(&mut self, cx: &mut Context<Self>) {
        let entries = self.files.entries.clone();
        let thumbs = self.files.thumbs.clone();
        let flags: std::collections::HashMap<_, _> =
            self.dashboard.flagged.iter().cloned().collect();
        self.files_table.update(cx, |state, cx| {
            state.delegate_mut().set(entries, thumbs, flags);
            state.refresh(cx);
        });
    }

    fn on_table_event(&mut self, event: &TableEvent, cx: &mut Context<Self>) {
        if let TableEvent::DoubleClickedRow(index) = event {
            self.open_file_row(*index, cx);
        }
    }

    fn open_file_row(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.files.entries.get(index).cloned() else {
            return;
        };
        if entry.kind != unifs_types::NodeKind::Folder {
            return;
        }
        let mut path = self.files.path.clone();
        path.push((entry.node_id, entry.name));
        self.load_folder(entry.node_id, path, cx);
    }

    fn set_encryption_default(&mut self, mode: EncryptionMode, cx: &mut Context<Self>) {
        self.settings_failure = None;
        self.submit(Command::SetEncryptionDefault { mode }, Intent::SetEncryption(mode), cx);
    }

    fn connect_more(&mut self, cx: &mut Context<Self>) {
        self.accounts_failure = None;
        self.submit(
            Command::ConnectAccount { provider: ProviderId::Gdrive, reconnect_account_id: None },
            Intent::ConnectMoreAccount,
            cx,
        );
    }

    fn reconnect_account(
        &mut self,
        account: &unifs_protocol::AccountSummary,
        cx: &mut Context<Self>,
    ) {
        self.accounts_failure = None;
        self.submit(
            Command::ConnectAccount {
                provider: account.provider,
                reconnect_account_id: Some(account.account_id),
            },
            Intent::ConnectMoreAccount,
            cx,
        );
    }

    fn disconnect_account(
        &mut self,
        account: unifs_protocol::AccountSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.entity().downgrade();
        let account_id = account.account_id;
        window.open_alert_dialog(cx, move |alert, _, _| {
            alert
                .title(format!("Disconnect \"{}\"?", account.display_identifier))
                .description(
                    "Unifs keeps this account's files but stops using it until you reconnect.",
                )
                .confirm()
                .ok_text("Disconnect")
                .on_ok({
                    let this = this.clone();
                    move |_, _, cx| {
                        let _ = this.update(cx, |this, cx| this.submit_disconnect(account_id, cx));
                        true
                    }
                })
        });
    }

    fn submit_disconnect(&mut self, account_id: unifs_types::AccountId, cx: &mut Context<Self>) {
        self.accounts_failure = None;
        self.submit(
            Command::DisconnectAccount { account_id },
            Intent::DisconnectAccount(account_id),
            cx,
        );
    }

    fn remove_account(
        &mut self,
        account: unifs_protocol::AccountSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.entity().downgrade();
        let account_id = account.account_id;
        window.open_alert_dialog(cx, move |alert, _, _| {
            alert
                .title(format!("Remove \"{}\"?", account.display_identifier))
                .description(
                    "This removes the account from the vault. Files stored only in this account are deleted permanently.",
                )
                .confirm()
                .ok_text("Remove")
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .on_ok({
                    let this = this.clone();
                    move |_, _, cx| {
                        let _ = this.update(cx, |this, cx| this.submit_remove(account_id, cx));
                        true
                    }
                })
        });
    }

    fn submit_remove(&mut self, account_id: unifs_types::AccountId, cx: &mut Context<Self>) {
        self.accounts_failure = None;
        self.submit(Command::RemoveAccount { account_id }, Intent::RemoveAccount(account_id), cx);
    }

    fn select(&mut self, destination: Destination, cx: &mut Context<Self>) {
        self.destination = destination;
        if destination == Destination::Files {
            self.ensure_files(cx);
        }
        cx.notify();
    }

    fn start_events(&mut self, cx: &mut Context<Self>) {
        let mut core = self.bus.handle();
        let mut events = core.event_receiver().clone();
        let task = cx.spawn(async move |this, cx| loop {
            match events.recv().await {
                Ok(event) => {
                    let _ = this.update(cx, |this, cx| {
                        this.apply_global_event(event, cx);
                    });
                }
                Err(_) => {
                    if events.is_closed() {
                        break;
                    }
                    let _ = this.update(cx, |this, cx| {
                        this.start_boot(cx);
                    });
                }
            }
        });
        self.tasks.push(task);
    }

    fn apply_global_event(&mut self, event: GlobalEvent, cx: &mut Context<Self>) {
        match event {
            GlobalEvent::VaultUnlocked(payload) => {
                self.session_vault = Some(payload.vault_id);
                self.boot.set_session(unifs_protocol::SessionState::Unlocked);
                self.load_dashboard(cx);
            }
            GlobalEvent::VaultLocked => {
                self.boot.set_session(unifs_protocol::SessionState::Locked);
                self.unlock_clear_pending = true;
                self.unlock_focus_pending = true;
                self.unlock.field_error = None;
                self.unlock.failure = None;
                self.recovery = None;
                self.create = None;
                self.recovery_dialog_open = false;
                self.destination = Destination::Dashboard;
            }
            GlobalEvent::SyncStateChanged(payload) => {
                if let Ok(now) = self.ports.clock().now() {
                    self.sync.observe(
                        payload.state,
                        payload.last_synced_revision,
                        payload.pending_local_changes,
                        now,
                    );
                }
            }
            GlobalEvent::RecoveryStatusChanged(payload) => {
                self.recovery_present = Some((payload.copies_present, payload.copies_total));
            }
            GlobalEvent::AccountStatusChanged(_) => {
                self.start_boot(cx);
                return;
            }
            GlobalEvent::FileFlagged(payload) => {
                self.dashboard.flag(payload.file_id, payload.reason);
            }
            GlobalEvent::OperationProgress(_) => {}
        }
        cx.notify();
    }

    fn connect_account(&mut self, cx: &mut Context<Self>) {
        if self.onboarding.is_connecting() {
            return;
        }
        self.onboarding.begin_connect();
        self.submit(
            Command::ConnectAccount { provider: ProviderId::Gdrive, reconnect_account_id: None },
            Intent::ConnectAccount,
            cx,
        );
        cx.notify();
    }

    fn begin_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let password = cx.new(|cx| InputState::new(window, cx).placeholder("Password"));
        let confirm = cx.new(|cx| InputState::new(window, cx).placeholder("Confirm password"));
        self.create = Some(CreateVault::new(password, confirm, EncryptionMode::Plain));
        let bus = self.bus.clone();
        let task = cx.spawn(async move |this, cx| {
            let settings = boot::query(&bus, unifs_protocol::Query::GetSettings).await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(unifs_protocol::QueryResult::Settings(snapshot)) = settings {
                    if let Some(form) = this.create.as_mut() {
                        form.encryption_default = snapshot.encryption_default;
                    }
                    cx.notify();
                }
            });
        });
        self.tasks.push(task);
        cx.notify();
    }

    fn submit_create(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.create.as_ref() else {
            return;
        };
        if form.submitting {
            return;
        }
        let password = form.password.read(cx).value().to_string();
        let confirm = form.confirm.read(cx).value().to_string();
        if password.is_empty() || password != confirm {
            if let Some(form) = self.create.as_mut() {
                form.mismatch = true;
                form.failure = None;
            }
            cx.notify();
            return;
        }
        let mode = form.encryption_default;
        if let Some(form) = self.create.as_mut() {
            form.mismatch = false;
            form.submitting = true;
            form.failure = None;
        }
        self.submit(
            Command::CreateVault {
                password: SecretString::new(password),
                encryption_default: mode,
            },
            Intent::CreateVault,
            cx,
        );
        cx.notify();
    }

    fn submit_unlock(&mut self, cx: &mut Context<Self>) {
        if self.unlock.submitting {
            return;
        }
        let password = self.unlock.password.read(cx).value().to_string();
        if password.is_empty() {
            self.unlock.empty = true;
            self.unlock.field_error = None;
            cx.notify();
            return;
        }
        self.unlock.empty = false;
        self.unlock.field_error = None;
        self.unlock.failure = None;
        self.unlock.submitting = true;
        self.submit(
            Command::UnlockVault { password: SecretString::new(password) },
            Intent::Unlock,
            cx,
        );
        cx.notify();
    }

    fn confirm_recovery_keys(&mut self, cx: &mut Context<Self>) {
        let Some(recovery) = self.recovery.as_mut() else {
            return;
        };
        if recovery.is_confirming() {
            return;
        }
        recovery.begin_confirm();
        self.submit(Command::ConfirmRecoveryKeysSaved, Intent::ConfirmRecoveryKeys, cx);
        cx.notify();
    }

    fn open_recovery_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(recovery) = self.recovery.as_ref() else {
            return;
        };
        let keys = recovery.keys().clone();
        let confirming = recovery.is_confirming();
        let failure = recovery.failure().map(|failure| failure.message());
        let this = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _window, _cx| {
            let mut content = v_flex().gap_3().child(Alert::warning(
                "recovery-warning",
                "Save these five keys now. They will not be shown again.",
            ));
            for (index, key) in keys.keys().iter().enumerate() {
                content = content.child(
                    gpui_kit::component::h_flex()
                        .gap_2()
                        .child(Label::new(format!("Key {}", index + 1)))
                        .child(
                            Clipboard::new(("recovery-copy", index))
                                .value(key.expose_secret().to_owned()),
                        ),
                );
            }
            if let Some(message) = failure {
                content =
                    content.child(Alert::error("recovery-error", SharedString::from(message)));
            }
            let confirm = Button::new("recovery-confirm")
                .primary()
                .label("I saved the keys")
                .loading(confirming)
                .disabled(confirming)
                .on_click({
                    let this = this.clone();
                    move |_, _, cx| {
                        let _ = this.update(cx, |this, cx| this.confirm_recovery_keys(cx));
                    }
                });
            dialog
                .title("Save your recovery keys")
                .overlay_closable(false)
                .keyboard(false)
                .close_button(false)
                .child(content)
                .footer(gpui_kit::component::dialog::DialogFooter::new().gap_2().child(confirm))
        });
    }

    fn submit(&mut self, command: Command, intent: Intent, cx: &mut Context<Self>) {
        match self.bus.submit(command) {
            Ok(submission) => {
                let request_id = submission.request_id;
                self.intents.insert(request_id, intent);
                let events = submission.handle.event_receiver().clone();
                let task = cx.spawn(async move |this, cx| {
                    while let Ok(event) = events.recv().await {
                        let terminal = event.is_terminal();
                        let _ = this.update(cx, |this, cx| {
                            this.apply_request_event(request_id, event, cx);
                        });
                        if terminal {
                            break;
                        }
                    }
                });
                self.tasks.push(task);
            }
            Err(failure) => match intent {
                Intent::ConnectAccount => self.onboarding.fail(failure),
                Intent::CreateVault => {
                    if let Some(form) = self.create.as_mut() {
                        form.submitting = false;
                        form.failure = Some(failure);
                    }
                }
                Intent::ConfirmRecoveryKeys => {
                    if let Some(recovery) = self.recovery.as_mut() {
                        recovery.fail(failure);
                    }
                }
                Intent::Unlock => {
                    self.unlock.submitting = false;
                    self.unlock.failure = Some(failure);
                }
                Intent::ConnectMoreAccount
                | Intent::DisconnectAccount(_)
                | Intent::RemoveAccount(_) => {
                    self.accounts_failure = Some(failure);
                }
                Intent::SetEncryption(_) => {
                    self.settings_failure = Some(failure);
                }
            },
        }
    }

    fn apply_request_event(
        &mut self,
        request_id: RequestId,
        event: RequestEvent,
        cx: &mut Context<Self>,
    ) {
        let intent = self.intents.get(&request_id).copied();
        match event {
            RequestEvent::Accepted | RequestEvent::Progress(_) => {}
            RequestEvent::Completed(result) => {
                self.intents.remove(&request_id);
                match (intent, result) {
                    (Some(Intent::ConnectAccount), CommandResult::AccountConnected { .. }) => {
                        self.onboarding.finish();
                        self.start_boot(cx);
                    }
                    (Some(Intent::ConnectAccount), _) => {
                        self.onboarding.finish();
                        self.onboarding.fail(Failure::protocol(ProtocolError::RequestStreamClosed));
                    }
                    (
                        Some(Intent::CreateVault),
                        CommandResult::VaultCreated { vault_id, recovery_keys, .. },
                    ) => {
                        self.session_vault = Some(vault_id);
                        self.create = None;
                        self.boot.set_session(unifs_protocol::SessionState::Unlocked);
                        self.recovery = recovery_keys.map(RecoveryKeys::new);
                        self.recovery_close_requested = false;
                        if self.recovery.is_none() {
                            self.recovery_dialog_open = false;
                        }
                    }
                    (Some(Intent::CreateVault), _) => {
                        if let Some(form) = self.create.as_mut() {
                            form.submitting = false;
                            form.failure =
                                Some(Failure::protocol(ProtocolError::RequestStreamClosed));
                        }
                    }
                    (Some(Intent::ConfirmRecoveryKeys), CommandResult::RecoveryKeysConfirmed) => {
                        if let Some(recovery) = self.recovery.as_mut() {
                            recovery.finish();
                        }
                        self.recovery = None;
                        self.recovery_close_requested = true;
                        self.boot.set_session(unifs_protocol::SessionState::Unlocked);
                    }
                    (Some(Intent::ConfirmRecoveryKeys), _) => {
                        if let Some(recovery) = self.recovery.as_mut() {
                            recovery.fail(Failure::protocol(ProtocolError::RequestStreamClosed));
                        }
                    }
                    (
                        Some(Intent::Unlock),
                        CommandResult::VaultUnlocked {
                            vault_id, envelope_revision, method, ..
                        },
                    ) => {
                        self.session_vault = Some(vault_id);
                        self.envelope_revision = Some(envelope_revision);
                        self.session_method = Some(method);
                        self.unlock.submitting = false;
                        self.unlock.empty = false;
                        self.unlock.field_error = None;
                        self.unlock.failure = None;
                        self.unlock_clear_pending = true;
                        self.boot.set_session(unifs_protocol::SessionState::Unlocked);
                    }
                    (Some(Intent::Unlock), _) => {
                        self.unlock.submitting = false;
                        self.unlock.failure =
                            Some(Failure::protocol(ProtocolError::RequestStreamClosed));
                    }
                    (Some(Intent::ConnectMoreAccount), CommandResult::AccountConnected { .. })
                    | (
                        Some(Intent::DisconnectAccount(_)),
                        CommandResult::AccountDisconnected { .. },
                    )
                    | (Some(Intent::RemoveAccount(_)), CommandResult::AccountRemoved { .. }) => {
                        self.start_boot(cx);
                    }
                    (
                        Some(
                            Intent::ConnectMoreAccount
                            | Intent::DisconnectAccount(_)
                            | Intent::RemoveAccount(_),
                        ),
                        _,
                    ) => {
                        self.accounts_failure =
                            Some(Failure::protocol(ProtocolError::RequestStreamClosed));
                    }
                    (
                        Some(Intent::SetEncryption(_)),
                        CommandResult::EncryptionDefaultSet { mode },
                    ) => {
                        self.dashboard.encryption = Some(mode);
                        self.settings_failure = None;
                    }
                    (Some(Intent::SetEncryption(_)), _) => {
                        self.settings_failure =
                            Some(Failure::protocol(ProtocolError::RequestStreamClosed));
                    }
                    _ => {}
                }
            }
            RequestEvent::Failed(error) => {
                self.intents.remove(&request_id);
                match intent {
                    Some(Intent::ConnectAccount) => {
                        self.onboarding.fail(Failure::Bus(Box::new(error)))
                    }
                    Some(Intent::CreateVault) => {
                        if let Some(form) = self.create.as_mut() {
                            form.submitting = false;
                            form.failure = Some(Failure::Bus(Box::new(error)));
                        }
                    }
                    Some(Intent::ConfirmRecoveryKeys) => {
                        if let Some(recovery) = self.recovery.as_mut() {
                            recovery.fail(Failure::Bus(Box::new(error)));
                        }
                    }
                    Some(Intent::Unlock) => {
                        self.unlock.submitting = false;
                        if error.code.as_str() == "app.vault.invalid_password" {
                            self.unlock.field_error = Some(catalog::message_for(&error));
                        } else {
                            self.unlock.failure = Some(Failure::Bus(Box::new(error)));
                        }
                    }
                    Some(
                        Intent::ConnectMoreAccount
                        | Intent::DisconnectAccount(_)
                        | Intent::RemoveAccount(_),
                    ) => {
                        self.accounts_failure = Some(Failure::Bus(Box::new(error)));
                    }
                    Some(Intent::SetEncryption(_)) => {
                        self.settings_failure = Some(Failure::Bus(Box::new(error)));
                    }
                    None => {}
                }
            }
        }
        cx.notify();
    }

    fn render_loading(&self) -> impl IntoElement {
        centered().child(Spinner::new()).child(Label::new("Loading").id("boot-loading"))
    }

    fn render_first_use(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let connecting = self.onboarding.is_connecting();
        let mut view = centered()
            .child(Label::new("Welcome to Unifs").id("boot-first-use"))
            .child(
                Label::new("Connect a storage account to create your encrypted vault.")
                    .id("boot-first-use-detail"),
            )
            .child(
                Button::new("boot-connect")
                    .primary()
                    .label("Connect account")
                    .loading(connecting)
                    .disabled(connecting)
                    .on_click(cx.listener(|this, _, _, cx| this.connect_account(cx))),
            );
        if let Some(failure) = self.onboarding.failure() {
            view =
                view.child(Alert::error("onboarding-error", SharedString::from(failure.message())));
        }
        view
    }

    fn render_interrupted(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut view = centered()
            .child(Label::new("Finish setting up your vault").id("boot-interrupted"))
            .child(
                Label::new("A storage account is connected, but no vault is ready yet.")
                    .id("boot-interrupted-detail"),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("boot-create").primary().label("Create a new vault").on_click(
                            cx.listener(|this, _, window, cx| {
                                this.begin_create(window, cx);
                            }),
                        ),
                    )
                    .child(Button::new("boot-restore").outline().label("Restore existing data")),
            );
        if let Some(failure) = self.onboarding.failure() {
            view =
                view.child(Alert::error("onboarding-error", SharedString::from(failure.message())));
        }
        view
    }

    fn render_create(&self, form: &CreateVault, cx: &mut Context<Self>) -> impl IntoElement {
        let encrypted = form.encryption_default == EncryptionMode::Encrypted;
        let mut view = centered()
            .child(Label::new("Create your vault").id("setup-title"))
            .child(
                Label::new("Choose a password and how files are stored by default.")
                    .id("setup-detail"),
            )
            .child(
                Input::new(&form.password)
                    .id("setup-password")
                    .content_type(InputContentType::Password)
                    .mask_toggle(),
            )
            .child(
                Input::new(&form.confirm)
                    .id("setup-confirm")
                    .content_type(InputContentType::Password),
            )
            .child(
                Switch::new("setup-encrypt")
                    .checked(encrypted)
                    .label("Encrypt files by default")
                    .on_change(cx.listener(|this, checked, _, cx| {
                        if let Some(form) = this.create.as_mut() {
                            form.encryption_default = if *checked {
                                EncryptionMode::Encrypted
                            } else {
                                EncryptionMode::Plain
                            };
                        }
                        cx.notify();
                    })),
            )
            .child(
                Button::new("setup-submit")
                    .primary()
                    .label("Create vault")
                    .loading(form.submitting)
                    .disabled(form.submitting)
                    .on_click(cx.listener(|this, _, _, cx| this.submit_create(cx))),
            )
            .child(Button::new("setup-back").ghost().label("Back").on_click(cx.listener(
                |this, _, _, cx| {
                    this.create = None;
                    cx.notify();
                },
            )));
        if form.mismatch {
            view = view.child(Label::new("The passwords do not match.").id("setup-mismatch"));
        }
        if let Some(failure) = form.failure.as_ref() {
            view = view.child(Alert::error("setup-error", SharedString::from(failure.message())));
        }
        view
    }

    fn render_unlock(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let submitting = self.unlock.submitting;
        let mut view = centered()
            .child(Label::new("Unlock your vault").id("boot-unlock"))
            .child(Label::new("Enter your password to continue.").id("boot-unlock-detail"))
            .child(
                Input::new(&self.unlock.password)
                    .id("unlock-password")
                    .content_type(InputContentType::Password)
                    .mask_toggle(),
            )
            .child(
                Button::new("unlock-submit")
                    .primary()
                    .label("Unlock")
                    .loading(submitting)
                    .disabled(submitting)
                    .on_click(cx.listener(|this, _, _, cx| this.submit_unlock(cx))),
            )
            .child(Button::new("unlock-recovery").ghost().label("Use a recovery key"));
        if self.unlock.empty {
            view = view.child(Label::new("Enter your password.").id("unlock-empty"));
        }
        if let Some(message) = self.unlock.field_error {
            view = view.child(Label::new(message).id("unlock-field-error"));
        }
        if let Some(failure) = self.unlock.failure.as_ref() {
            view = view.child(Alert::error("unlock-error", SharedString::from(failure.message())));
        }
        view
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let menu = SidebarMenu::new()
            .child(self.render_nav_item(Destination::Dashboard, cx))
            .child(self.render_nav_item(Destination::Files, cx))
            .child(self.render_nav_item(Destination::Accounts, cx))
            .child(self.render_nav_item(Destination::Security, cx))
            .child(self.render_nav_item(Destination::Settings, cx));
        Sidebar::new("nav")
            .header(
                gpui_kit::component::sidebar::SidebarHeader::new()
                    .child(Label::new("Unifs").id("nav-title")),
            )
            .child(menu)
    }

    fn render_nav_item(&self, destination: Destination, cx: &mut Context<Self>) -> SidebarMenuItem {
        SidebarMenuItem::new(destination.title())
            .icon(Icon::new(destination.icon()))
            .active(self.destination == destination)
            .on_click(cx.listener(move |this, _, _, cx| this.select(destination, cx)))
    }

    fn render_status_bar(&self) -> impl IntoElement {
        let now = self.ports.clock().now().unwrap_or(Timestamp { unix_ms: 0 });
        StatusBar::new()
            .left(Label::new(self.sync.line(now)).id("status-sync"))
            .right(Label::new(format!("{} running", self.sync.pending())).id("status-pending"))
    }

    fn render_workspace(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex().items_stretch().size_full().child(self.render_sidebar(cx)).child(
            v_flex()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .px_4()
                        .py_3()
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .child(Label::new(self.destination.title()).id("destination-title")),
                )
                .child(div().flex_1().min_h_0().child(self.render_destination(cx)))
                .child(self.render_status_bar()),
        )
    }

    fn render_destination(&self, cx: &mut Context<Self>) -> impl IntoElement {
        match self.destination {
            Destination::Dashboard => self.render_dashboard(cx).into_any_element(),
            Destination::Files => self.render_files(cx),
            Destination::Accounts => self.render_accounts(cx),
            Destination::Settings => self.render_settings(cx),
            other => centered()
                .child(Label::new(other.title()).id(other.element_id()))
                .into_any_element(),
        }
    }

    fn render_settings(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let encryption = self.dashboard.encryption.unwrap_or(EncryptionMode::Plain);
        let encrypted = encryption == EncryptionMode::Encrypted;
        let session = match self.boot.session() {
            Some(unifs_protocol::SessionState::NoVault) => "No vault",
            Some(unifs_protocol::SessionState::Locked) => "Locked",
            Some(unifs_protocol::SessionState::Unlocked) => "Unlocked",
            None => "Unknown",
        };
        let vault =
            self.session_vault.map_or_else(|| "-".to_owned(), |vault_id| vault_id.to_string());
        let method =
            self.session_method.map_or_else(|| "-".to_owned(), |method| format!("{method:?}"));
        let revision = self
            .sync
            .last_revision()
            .map_or_else(|| "-".to_owned(), |revision| revision.0.to_string());
        let envelope = self
            .envelope_revision
            .map_or_else(|| "-".to_owned(), |revision| revision.0.to_string());
        let mut view = v_flex()
            .gap_3()
            .p_4()
            .size_full()
            .child(Label::new("Settings").id("settings-title"))
            .child(Label::new("Encryption default").id("settings-encryption-title"))
            .child(
                Switch::new("settings-encryption")
                    .checked(encrypted)
                    .label("Encrypt new files by default")
                    .on_change(cx.listener(|this, checked, _, cx| {
                        let mode = if *checked {
                            EncryptionMode::Encrypted
                        } else {
                            EncryptionMode::Plain
                        };
                        this.set_encryption_default(mode, cx);
                    })),
            )
            .child(Label::new("Session").id("settings-session-title"))
            .child(Label::new(format!("State: {session}")).id("settings-session"))
            .child(Label::new(format!("Vault: {vault}")).id("settings-vault"))
            .child(Label::new(format!("Unlock method: {method}")).id("settings-method"))
            .child(Label::new(format!("Vault revision: {revision}")).id("settings-revision"))
            .child(Label::new(format!("Envelope revision: {envelope}")).id("settings-envelope"))
            .child(
                Label::new("Password at launch is not configurable in this release.")
                    .id("settings-launch-note"),
            );
        if let Some(failure) = self.settings_failure.as_ref() {
            view =
                view.child(Alert::error("settings-error", SharedString::from(failure.message())));
        }
        view.into_any_element()
    }

    fn render_accounts(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let accounts = self.boot.accounts().unwrap_or(&[]);
        let mut view = v_flex().gap_3().p_4().size_full().child(
            h_flex()
                .justify_between()
                .items_center()
                .child(Label::new("Accounts").id("accounts-title"))
                .child(
                    Button::new("accounts-connect")
                        .label("Connect account")
                        .on_click(cx.listener(|this, _, _, cx| this.connect_more(cx))),
                ),
        );
        if let Some(failure) = self.accounts_failure.as_ref() {
            view =
                view.child(Alert::error("accounts-error", SharedString::from(failure.message())));
        }
        if accounts.is_empty() {
            view = view.child(Label::new("No accounts are connected.").id("accounts-empty"));
        }
        for (index, account) in accounts.iter().enumerate() {
            let account_id = account.account_id;
            let mut actions = h_flex().gap_2();
            if account.status == unifs_types::AccountStatus::Disconnected {
                actions = actions.child(
                    Button::new(format!("account-reconnect-{account_id}"))
                        .outline()
                        .label("Reconnect")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(account) =
                                this.boot.accounts().and_then(|accounts| accounts.get(index))
                            {
                                let account = account.clone();
                                this.reconnect_account(&account, cx);
                            }
                        })),
                );
                actions = actions.child(
                    Button::new(format!("account-remove-{account_id}"))
                        .danger()
                        .label("Remove")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(account) =
                                this.boot.accounts().and_then(|accounts| accounts.get(index))
                            {
                                let account = account.clone();
                                this.remove_account(account, window, cx);
                            }
                        })),
                );
            } else {
                actions = actions.child(
                    Button::new(format!("account-disconnect-{account_id}"))
                        .outline()
                        .label("Disconnect")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(account) =
                                this.boot.accounts().and_then(|accounts| accounts.get(index))
                            {
                                let account = account.clone();
                                this.disconnect_account(account, window, cx);
                            }
                        })),
                );
            }
            let usage = account.used_capacity_bytes.map_or_else(
                || "-".to_owned(),
                |used| match account.total_capacity_bytes {
                    Some(total) => {
                        format!(
                            "{} of {}",
                            dashboard::format_bytes(used),
                            dashboard::format_bytes(total)
                        )
                    }
                    None => dashboard::format_bytes(used),
                },
            );
            view = view.child(
                h_flex()
                    .id(format!("account-row-{account_id}"))
                    .test_support()
                    .w_full()
                    .flex_wrap()
                    .gap_4()
                    .items_center()
                    .px_3()
                    .py_2()
                    .rounded(cx.theme().radius)
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(Label::new(account.display_identifier.clone()))
                    .child(Label::new(format!("{:?}", account.role)))
                    .child(Label::new(format!("{:?}", account.status)))
                    .child(Label::new(usage))
                    .child(actions),
            );
        }
        view.into_any_element()
    }

    fn render_files(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let trail = self.files.breadcrumbs();
        let breadcrumb_text =
            trail.iter().map(|(_, name)| name.clone()).collect::<Vec<_>>().join(" / ");
        let mut breadcrumb = Breadcrumb::new();
        for (index, (node_id, name)) in trail.iter().enumerate() {
            let prefix = trail.iter().skip(1).take(index).cloned().collect::<Vec<_>>();
            let target = *node_id;
            breadcrumb = breadcrumb.child(BreadcrumbItem::new(name.clone()).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.load_folder(target, prefix.clone(), cx);
                },
            )));
        }
        let mut view = v_flex().gap_3().p_4().size_full();
        let mut toolbar = h_flex()
            .gap_2()
            .items_center()
            .child(Input::new(&self.search).id("files-search").cleanable(true).w_56())
            .child(
                Button::new("files-search-submit")
                    .label("Search")
                    .on_click(cx.listener(|this, _, _, cx| this.submit_search(cx))),
            );
        if self.files.query_text.is_some() {
            toolbar = toolbar.child(Button::new("files-clear").ghost().label("Clear").on_click(
                cx.listener(|this, _, _, cx| {
                    if let Some(folder) = this.files.folder {
                        let path = this.files.path.clone();
                        this.load_folder(folder, path, cx);
                    }
                }),
            ));
        }
        view = view.child(toolbar).child(Label::new(breadcrumb_text).id("files-breadcrumb"));
        if let Some(text) = self.files.query_text.as_ref() {
            view = view.child(Label::new(format!("Results for {text}")).id("files-search-active"));
        }
        view = view.child(breadcrumb);
        if self.files.loading {
            view = view.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Spinner::new())
                    .child(Label::new("Loading files")),
            );
        } else if let Some(failure) = self.files.failure.as_ref() {
            view = view.child(Alert::error("files-error", SharedString::from(failure.message())));
        } else {
            view = view.child(DataTable::new(&self.files_table));
        }
        view.into_any_element()
    }

    fn render_dashboard(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let mut view = v_flex().gap_4().p_6();
        if self.dashboard.stats.is_none() && self.dashboard.failure.is_none() {
            return view
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(Spinner::new())
                        .child(Label::new("Loading dashboard")),
                )
                .into_any_element();
        }
        if let Some(failure) = self.dashboard.failure.as_ref() {
            view =
                view.child(Alert::error("dashboard-error", SharedString::from(failure.message())));
        }
        let accounts = self.boot.accounts().map_or(0, |accounts| accounts.len());
        let used = self.dashboard.stats.as_ref().map_or_else(
            || "-".to_owned(),
            |stats| dashboard::format_bytes(stats.used_capacity_bytes),
        );
        let available = self
            .dashboard
            .stats
            .as_ref()
            .map_or_else(|| "-".to_owned(), |stats| dashboard::format_bytes(stats.available_bytes));
        let copies = self
            .dashboard
            .copies
            .or(self.recovery_present)
            .map_or_else(|| "-".to_owned(), |(present, total)| format!("{present} of {total}"));
        let encryption = self
            .dashboard
            .encryption
            .map_or("-", |mode| match mode {
                EncryptionMode::Plain => "Plain",
                EncryptionMode::Encrypted => "Encrypted",
            })
            .to_owned();
        view = view.child(
            h_flex()
                .gap_3()
                .flex_wrap()
                .child(self.tile(cx, "dashboard-stat-accounts", "Accounts", accounts.to_string()))
                .child(self.tile(cx, "dashboard-stat-used", "Used", used))
                .child(self.tile(cx, "dashboard-stat-available", "Available", available))
                .child(self.tile(cx, "dashboard-stat-recovery", "Recovery copies", copies))
                .child(self.tile(
                    cx,
                    "dashboard-stat-encryption",
                    "Default protection",
                    encryption,
                )),
        );
        if let Some(stats) = self.dashboard.stats.as_ref() {
            let mut rows = v_flex().gap_2();
            for (index, usage) in stats.accounts.iter().enumerate() {
                rows = rows.child(
                    h_flex()
                        .id(("account-usage", index))
                        .gap_3()
                        .px_3()
                        .py_2()
                        .rounded(cx.theme().radius)
                        .border_1()
                        .border_color(cx.theme().border)
                        .child(Label::new(usage.account_id.to_string()))
                        .child(Label::new(format!(
                            "{} used · {} reserved",
                            dashboard::format_bytes(usage.used_capacity_bytes),
                            dashboard::format_bytes(usage.reserved_bytes)
                        ))),
                );
            }
            if stats.accounts.is_empty() {
                rows = rows.child(Label::new("No accounts are connected.").id("dashboard-empty"));
            }
            view =
                view.child(Label::new("Per-account usage").id("dashboard-usage-title")).child(rows);
        }
        let mut flagged = v_flex().gap_2();
        for (node_id, reason) in &self.dashboard.flagged {
            flagged = flagged.child(
                h_flex()
                    .id(format!("flagged-{node_id}"))
                    .test_support()
                    .gap_3()
                    .child(Label::new(node_id.to_string()))
                    .child(
                        Label::new(dashboard::flag_label(*reason))
                            .id(format!("flagged-reason-{node_id}")),
                    ),
            );
        }
        if self.dashboard.flagged.is_empty() {
            flagged = flagged.child(
                Label::new(
                    "No files were flagged in this session. Flags appear when a file is found changed at upload or access time.",
                )
                .id("dashboard-flagged-empty"),
            );
        }
        view.child(Label::new("Flagged files").id("dashboard-flagged-title"))
            .child(flagged)
            .into_any_element()
    }

    fn tile(
        &self,
        cx: &mut Context<Self>,
        id: &'static str,
        title: &'static str,
        value: String,
    ) -> impl IntoElement {
        v_flex()
            .gap_1()
            .px_4()
            .py_3()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .child(Label::new(title))
            .child(Label::new(value).id(id))
    }

    fn render_failure(
        &self,
        failure: crate::state::Failure,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let message = SharedString::from(failure.message());
        centered().child(Alert::error("boot-error", message)).child(
            Button::new("boot-retry")
                .label("Retry")
                .on_click(cx.listener(|this, _, _, cx| this.start_boot(cx))),
        )
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.unlock_clear_pending {
            self.unlock_clear_pending = false;
            let password = self.unlock.password.clone();
            password.update(cx, |state, cx| state.set_value("", window, cx));
        }
        if self.recovery_close_requested {
            self.recovery_close_requested = false;
            if self.recovery_dialog_open {
                self.recovery_dialog_open = false;
                window.close_dialog(cx);
            }
        }
        if self.recovery.is_some() && !self.recovery_dialog_open {
            self.recovery_dialog_open = true;
            self.open_recovery_dialog(window, cx);
        }
        let surface = self.boot.surface();
        if matches!(surface, BootSurface::Unlock) && self.unlock_focus_pending {
            self.unlock_focus_pending = false;
            let handle = self.unlock.password.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
        if matches!(surface, BootSurface::Workspace) && self.focus_pending {
            self.focus_pending = false;
            window.focus(&self.focus_handle, cx);
        }
        let body: gpui_kit::AnyElement = match surface {
            BootSurface::Loading => self.render_loading().into_any_element(),
            BootSurface::FirstUse => self.render_first_use(cx).into_any_element(),
            BootSurface::InterruptedOnboarding => match self.create.as_ref() {
                Some(form) => self.render_create(form, cx).into_any_element(),
                None => self.render_interrupted(cx).into_any_element(),
            },
            BootSurface::Unlock => self.render_unlock(cx).into_any_element(),
            BootSurface::Workspace => self.render_workspace(cx).into_any_element(),
            BootSurface::Failed(failure) => self.render_failure(failure, cx).into_any_element(),
        };
        div()
            .size_full()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|_this, _: &Quit, _, cx| cx.quit()))
            .on_action(cx.listener(|this, _: &About, _, cx| {
                this.select(Destination::Dashboard, cx);
            }))
            .on_action(cx.listener(|this, _: &ShowDashboard, _, cx| {
                this.select(Destination::Dashboard, cx);
            }))
            .on_action(cx.listener(|this, _: &ShowFiles, _, cx| {
                this.select(Destination::Files, cx);
            }))
            .on_action(cx.listener(|this, _: &ShowAccounts, _, cx| {
                this.select(Destination::Accounts, cx);
            }))
            .on_action(cx.listener(|this, _: &ShowSecurity, _, cx| {
                this.select(Destination::Security, cx);
            }))
            .on_action(cx.listener(|this, _: &ShowSettings, _, cx| {
                this.select(Destination::Settings, cx);
            }))
            .on_action(cx.listener(|this, _: &Search, _, cx| {
                this.select(Destination::Files, cx);
            }))
            .on_action(cx.listener(|this, _: &NewFolder, _, cx| {
                this.select(Destination::Files, cx);
            }))
            .on_action(cx.listener(|_, _: &RenameSelected, _, _cx| {}))
            .on_action(cx.listener(|_, _: &DeleteSelected, _, _cx| {}))
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(body)
    }
}

async fn fetch_thumbnails(
    bus: &Bus,
    reply: &Result<QueryResult, Failure>,
) -> Vec<(unifs_types::NodeId, Vec<u8>)> {
    let entries = match reply {
        Ok(QueryResult::FolderListing(listing)) => &listing.entries,
        Ok(QueryResult::SearchResults(results)) => &results.matches,
        _ => return Vec::new(),
    };
    let mut thumbs = Vec::new();
    for entry in entries.iter().filter(|entry| entry.has_thumbnail) {
        if let Ok(QueryResult::Thumbnail(thumbnail)) =
            boot::query(bus, Query::GetThumbnail { node_id: entry.node_id }).await
        {
            if let Some(bytes) = thumbnail.image {
                thumbs.push((entry.node_id, bytes));
            }
        }
    }
    thumbs
}

fn menus() -> Vec<Menu> {
    vec![
        Menu::new("File").items([
            MenuItem::action("New folder…", NewFolder),
            MenuItem::action("Rename", RenameSelected),
            MenuItem::action("Delete", DeleteSelected),
            MenuItem::separator(),
            MenuItem::action("Quit", Quit),
        ]),
        Menu::new("Edit").items([MenuItem::action("Search", Search)]),
        Menu::new("View").items([
            MenuItem::action("Dashboard", ShowDashboard),
            MenuItem::action("Files", ShowFiles),
            MenuItem::action("Accounts", ShowAccounts),
            MenuItem::action("Security", ShowSecurity),
            MenuItem::action("Settings", ShowSettings),
        ]),
        Menu::new("Help").items([MenuItem::action("About Unifs", About)]),
    ]
}

fn centered() -> gpui_kit::Div {
    v_flex().size_full().items_center().justify_center().gap_4().p_8()
}

#[cfg(test)]
mod tests;
