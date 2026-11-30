use super::prelude::*;
use super::{centered, Workspace};

impl Workspace {
    pub(crate) fn render_boot_accounts(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let mut view = v_flex().gap_2();
        let locked = self.boot.session() == Some(protocol::SessionState::Locked);
        for account in self.boot.accounts().unwrap_or(&[]) {
            let account_id = account.account_id;
            let label = account.display_identifier.clone();
            let can_reconnect = !locked || account.status == types::AccountStatus::Active;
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

    pub(crate) fn render_loading(&self) -> impl IntoElement {
        centered().child(Spinner::new()).child(Label::new("Loading").id("boot-loading"))
    }

    pub(crate) fn render_first_use(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let connecting = self.onboarding.is_connecting();
        let mut actions = h_flex().gap_2().child(
            Button::new("boot-connect")
                .primary()
                .label("Connect account")
                .loading(connecting)
                .disabled(connecting)
                .on_click(cx.listener(|this, _, _, cx| this.connect_account(cx))),
        );
        if self.connect_request.is_some() {
            actions = actions.child(
                Button::new("boot-cancel-connect")
                    .outline()
                    .label("Cancel")
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_connect(cx))),
            );
        }
        let mut view = centered()
            .child(Label::new("Welcome to Unifs").id("boot-first-use"))
            .child(
                Label::new("Connect a storage account to create your encrypted vault.")
                    .id("boot-first-use-detail"),
            )
            .child(actions);
        if let Some(failure) = self.onboarding.failure() {
            view =
                view.child(Alert::error("onboarding-error", SharedString::from(failure.message())));
        }
        if let Some(notice) = self.onboarding.notice() {
            view = view.child(Label::new(notice).id("onboarding-notice"));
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
            .child({
                let mut actions = h_flex().gap_2().child(
                    Button::new("boot-create").primary().label("Create a new vault").on_click(
                        cx.listener(|this, _, window, cx| {
                            this.begin_create(window, cx);
                        }),
                    ),
                );
                if self.connect_request.is_some() {
                    actions = actions.child(
                        Button::new("boot-cancel-connect")
                            .outline()
                            .label("Cancel")
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_connect(cx))),
                    );
                }
                actions
            })
            .child(self.render_boot_accounts(cx));
        if let Some(failure) = self.onboarding.failure() {
            view =
                view.child(Alert::error("onboarding-error", SharedString::from(failure.message())));
        }
        if let Some(notice) = self.onboarding.notice() {
            view = view.child(Label::new(notice).id("onboarding-notice"));
        }
        if let Some(notice) = self.accounts_notice {
            view = view.child(Label::new(notice).id("onboarding-notice"));
        }
        if let Some(failure) = self.accounts_failure.as_ref() {
            view = view
                .child(Alert::error("boot-account-error", SharedString::from(failure.message())));
        }
        if let Some(panel) = self.render_remove_confirm(cx) {
            view = view.child(panel);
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
        centered().child(
            crate::components::ErrorRow::new(failure.code(), failure.kind(), failure.message())
                .id("boot-error")
                .action(
                    Button::new("boot-retry")
                        .label("Retry")
                        .on_click(cx.listener(|this, _, _, cx| this.start_boot(cx))),
                ),
        )
    }
}
