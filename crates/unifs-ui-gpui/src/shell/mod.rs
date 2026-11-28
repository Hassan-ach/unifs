use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::component::{
    alert::Alert,
    button::{Button, ButtonVariants as _},
    clipboard::Clipboard,
    input::{Input, InputContentType, InputEvent, InputState},
    label::Label,
    spinner::Spinner,
    switch::Switch,
    v_flex, ActiveTheme as _, Disableable as _, WindowExt as _,
};
use gpui_kit::{
    div, AppContext as _, Context, Focusable as _, IntoElement, ParentElement, Render,
    SharedString, Styled, Subscription, Task, Window,
};
use unifs_protocol::{
    Command, CommandResult, CoreHandle, ProtocolError, RequestEvent, SecretString,
};
use unifs_types::{EncryptionMode, ProviderId, RequestId};

use crate::boot::{self, BootModel, BootSurface};
use crate::catalog;
use crate::onboarding::{CreateVault, Onboarding};
use crate::ports::UiPorts;
use crate::recovery_keys::RecoveryKeys;
use crate::state::{Bus, Failure};
use crate::unlock::Unlock;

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
    subscriptions: Vec<Subscription>,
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
            subscriptions: vec![subscription],
            intents: HashMap::new(),
            tasks: Vec::new(),
        };
        workspace.start_boot(cx);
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

    fn render_workspace(&self) -> impl IntoElement {
        centered().child(Label::new("Workspace").id("boot-workspace"))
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
            let _ = password.update(cx, |state, cx| state.set_value("", window, cx));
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
        let body: gpui_kit::AnyElement = match surface {
            BootSurface::Loading => self.render_loading().into_any_element(),
            BootSurface::FirstUse => self.render_first_use(cx).into_any_element(),
            BootSurface::InterruptedOnboarding => match self.create.as_ref() {
                Some(form) => self.render_create(form, cx).into_any_element(),
                None => self.render_interrupted(cx).into_any_element(),
            },
            BootSurface::Unlock => self.render_unlock(cx).into_any_element(),
            BootSurface::Workspace => self.render_workspace().into_any_element(),
            BootSurface::Failed(failure) => self.render_failure(failure, cx).into_any_element(),
        };
        div().size_full().bg(cx.theme().background).text_color(cx.theme().foreground).child(body)
    }
}

fn centered() -> gpui_kit::Div {
    v_flex().size_full().items_center().justify_center().gap_4().p_8()
}

#[cfg(test)]
mod tests;
