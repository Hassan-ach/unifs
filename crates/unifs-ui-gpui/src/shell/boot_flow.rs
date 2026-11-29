use super::prelude::*;
use super::{centered, Destination, Intent, Workspace};

impl Workspace {
    pub(crate) fn start_boot(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn apply_boot(
        &mut self,
        loaded: Result<boot::BootData, crate::state::Failure>,
        cx: &mut Context<Self>,
    ) {
        match loaded {
            Ok(data) => {
                self.boot.set_session(data.session);
                self.boot.set_accounts(data.accounts);
                self.accounts_failure = None;
                if data.session == unifs_protocol::SessionState::Locked {
                    self.unlock_focus_pending = true;
                }
                if data.session == unifs_protocol::SessionState::Unlocked {
                    self.load_dashboard(cx);
                    if self.destination == Destination::Files {
                        self.ensure_files(cx);
                    }
                }
            }
            Err(failure) => self.boot.fail(failure),
        }
        cx.notify();
    }

    pub(crate) fn load_dashboard(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn apply_dashboard(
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

    pub(crate) fn connect_account(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn boot_reconnect(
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
        cx.notify();
    }

    fn render_boot_accounts(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let mut view = v_flex().gap_2();
        let locked = self.boot.session() == Some(unifs_protocol::SessionState::Locked);
        for account in self.boot.accounts().unwrap_or(&[]) {
            let account_id = account.account_id;
            let label = account.display_identifier.clone();
            let can_reconnect = !locked || account.status == unifs_types::AccountStatus::Active;
            let mut row =
                h_flex().gap_2().child(Label::new(label).id(format!("boot-account-{account_id}")));
            if can_reconnect {
                let reconnecting = account.clone();
                row = row.child(
                    Button::new(format!("boot-reconnect-{account_id}"))
                        .outline()
                        .label("Reconnect")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.boot_reconnect(&reconnecting, cx);
                        })),
                );
            }
            if !locked {
                let removing = account.clone();
                row = row.child(
                    Button::new(format!("boot-remove-{account_id}"))
                        .danger()
                        .label("Remove")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.remove_account(removing.clone(), window, cx);
                        })),
                );
            }
            view = view.child(row);
        }
        view.into_any_element()
    }

    pub(crate) fn begin_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(crate) fn submit_create(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn submit_unlock(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn begin_recovery_unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let recovery_key = cx.new(|cx| InputState::new(window, cx).placeholder("Recovery key"));
        let new_password = cx.new(|cx| InputState::new(window, cx).placeholder("New password"));
        let confirm = cx.new(|cx| InputState::new(window, cx).placeholder("Confirm new password"));
        self.recovery_unlock = Some(RecoveryUnlock::new(recovery_key, new_password, confirm));
        self.unlock.empty = false;
        self.unlock.field_error = None;
        self.unlock.failure = None;
        cx.notify();
    }

    pub(crate) fn close_recovery_unlock(&mut self, cx: &mut Context<Self>) {
        self.recovery_unlock = None;
        cx.notify();
    }

    pub(crate) fn submit_recovery_unlock(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.recovery_unlock.as_ref() else {
            return;
        };
        if form.submitting {
            return;
        }
        let key = form.recovery_key.read(cx).value().trim().to_owned();
        let password = form.new_password.read(cx).value().to_string();
        let confirm = form.confirm.read(cx).value().to_string();
        let empty_key = key.is_empty();
        let empty_password = password.is_empty() || confirm.is_empty();
        let mismatch = !empty_password && password != confirm;
        if let Some(form) = self.recovery_unlock.as_mut() {
            form.reset_feedback();
            form.empty_key = empty_key;
            form.empty_password = empty_password;
            form.mismatch = mismatch;
        }
        if empty_key || empty_password || mismatch {
            cx.notify();
            return;
        }
        if let Some(form) = self.recovery_unlock.as_mut() {
            form.submitting = true;
        }
        self.submit(
            Command::UnlockWithRecoveryKey {
                recovery_key: SecretString::new(key),
                new_password: SecretString::new(password),
            },
            Intent::UnlockWithRecoveryKey,
            cx,
        );
        cx.notify();
    }

    pub(crate) fn confirm_recovery_keys(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn open_recovery_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(crate) fn render_loading(&self) -> impl IntoElement {
        centered().child(Spinner::new()).child(Label::new("Loading").id("boot-loading"))
    }

    pub(crate) fn render_first_use(&self, cx: &mut Context<Self>) -> impl IntoElement {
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

    pub(crate) fn render_interrupted(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
            )
            .child(self.render_boot_accounts(cx));
        if let Some(failure) = self.onboarding.failure() {
            view =
                view.child(Alert::error("onboarding-error", SharedString::from(failure.message())));
        }
        if let Some(failure) = self.accounts_failure.as_ref() {
            view = view
                .child(Alert::error("boot-account-error", SharedString::from(failure.message())));
        }
        view
    }

    pub(crate) fn render_create(
        &self,
        form: &CreateVault,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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

    pub(crate) fn render_unlock(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        if let Some(form) = self.recovery_unlock.as_ref() {
            return self.render_recovery_unlock(form, cx).into_any_element();
        }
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
            .child(Button::new("unlock-recovery").ghost().label("Use a recovery key").on_click(
                cx.listener(|this, _, window, cx| {
                    this.begin_recovery_unlock(window, cx);
                }),
            ))
            .child(self.render_boot_accounts(cx));
        if self.unlock.empty {
            view = view.child(Label::new("Enter your password.").id("unlock-empty"));
        }
        if let Some(message) = self.unlock.field_error {
            view = view.child(Label::new(message).id("unlock-field-error"));
        }
        if let Some(failure) = self.unlock.failure.as_ref() {
            view = view.child(Alert::error("unlock-error", SharedString::from(failure.message())));
        }
        if let Some(failure) = self.accounts_failure.as_ref() {
            view = view
                .child(Alert::error("boot-account-error", SharedString::from(failure.message())));
        }
        view.into_any_element()
    }

    pub(crate) fn render_recovery_unlock(
        &self,
        form: &RecoveryUnlock,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut view = centered()
            .child(Label::new("Unlock with a recovery key").id("boot-unlock-recovery"))
            .child(
                Label::new("Enter one recovery key and choose a new password.")
                    .id("boot-unlock-recovery-detail"),
            )
            .child(
                Input::new(&form.recovery_key)
                    .id("unlock-recovery-key")
                    .content_type(InputContentType::Password)
                    .mask_toggle(),
            )
            .child(
                Input::new(&form.new_password)
                    .id("unlock-recovery-password")
                    .content_type(InputContentType::Password),
            )
            .child(
                Input::new(&form.confirm)
                    .id("unlock-recovery-confirm")
                    .content_type(InputContentType::Password),
            )
            .child(
                Button::new("unlock-recovery-submit")
                    .primary()
                    .label("Unlock")
                    .loading(form.submitting)
                    .disabled(form.submitting)
                    .on_click(cx.listener(|this, _, _, cx| this.submit_recovery_unlock(cx))),
            )
            .child(
                Button::new("unlock-recovery-back")
                    .ghost()
                    .label("Back")
                    .on_click(cx.listener(|this, _, _, cx| this.close_recovery_unlock(cx))),
            );
        if form.empty_key {
            view = view.child(Label::new("Enter a recovery key.").id("unlock-recovery-empty-key"));
        }
        if form.empty_password {
            view = view.child(
                Label::new("Enter the new password twice.").id("unlock-recovery-empty-password"),
            );
        }
        if form.mismatch {
            view = view.child(
                Label::new("The new passwords do not match.").id("unlock-recovery-mismatch"),
            );
        }
        if let Some(message) = form.key_error {
            view = view.child(Label::new(message).id("unlock-recovery-key-error"));
        }
        if let Some(failure) = form.failure.as_ref() {
            view = view.child(Alert::error(
                "unlock-recovery-error",
                SharedString::from(failure.message()),
            ));
        }
        view
    }

    pub(crate) fn render_failure(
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
