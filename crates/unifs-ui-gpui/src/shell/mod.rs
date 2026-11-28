use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::component::{
    alert::Alert,
    button::{Button, ButtonVariants as _},
    clipboard::Clipboard,
    h_flex,
    input::{Input, InputContentType, InputEvent, InputState},
    label::Label,
    sidebar::{Sidebar, SidebarMenu, SidebarMenuItem},
    spinner::Spinner,
    status_bar::StatusBar,
    switch::Switch,
    v_flex, ActiveTheme as _, Disableable as _, Icon, WindowExt as _,
};
use gpui_kit::{
    assets::IconName, div, AppContext as _, Context, Focusable as _, InteractiveElement as _,
    IntoElement, Menu, MenuItem, ParentElement, Render, SharedString, Styled, Subscription, Task,
    Window,
};
use unifs_protocol::{
    Command, CommandResult, CoreHandle, GlobalEvent, ProtocolError, RequestEvent, SecretString,
};
use unifs_types::{EncryptionMode, ProviderId, RequestId, Timestamp};

use crate::boot::{self, BootModel, BootSurface};
use crate::catalog;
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
            focus_handle,
            focus_pending: true,
            _subscriptions: vec![subscription],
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
            }
            Err(failure) => self.boot.fail(failure),
        }
        cx.notify();
    }

    fn select(&mut self, destination: Destination, cx: &mut Context<Self>) {
        self.destination = destination;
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
            GlobalEvent::VaultUnlocked(_) => {
                self.boot.set_session(unifs_protocol::SessionState::Unlocked);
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
            GlobalEvent::FileFlagged(_) | GlobalEvent::OperationProgress(_) => {}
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
                        CommandResult::VaultCreated { recovery_keys, .. },
                    ) => {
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
                    (Some(Intent::Unlock), CommandResult::VaultUnlocked { .. }) => {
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
        let _ = cx;
        centered().child(Label::new(self.destination.title()).id(self.destination.element_id()))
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
