use super::prelude::*;
use super::{Intent, Workspace};

pub(crate) enum SecurityForm {
    Password {
        current: gpui_kit::Entity<InputState>,
        new: gpui_kit::Entity<InputState>,
        confirm: gpui_kit::Entity<InputState>,
    },
    Regenerate {
        password: gpui_kit::Entity<InputState>,
    },
    Rotate {
        password: gpui_kit::Entity<InputState>,
    },
}

#[derive(Default)]
pub(crate) struct Security {
    pub form: Option<SecurityForm>,
    pub submitting: bool,
    pub empty: bool,
    pub mismatch: bool,
    pub field_error: Option<&'static str>,
    pub failure: Option<Failure>,
    pub notice: Option<&'static str>,
    /// Incremented whenever the form is opened, replaced, or cancelled. A
    /// completion from an older generation must not touch the current form.
    pub generation: u64,
}

impl Workspace {
    fn reset_security_feedback(&mut self) {
        self.security.submitting = false;
        self.security.empty = false;
        self.security.mismatch = false;
        self.security.field_error = None;
        self.security.failure = None;
        self.security.notice = None;
    }

    pub(crate) fn begin_change_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = cx.new(|cx| InputState::new(window, cx).placeholder("Current password"));
        let new = cx.new(|cx| InputState::new(window, cx).placeholder("New password"));
        let confirm = cx.new(|cx| InputState::new(window, cx).placeholder("Confirm new password"));
        self.security.form = Some(SecurityForm::Password { current, new, confirm });
        self.security.generation = self.security.generation.wrapping_add(1);
        self.reset_security_feedback();
        cx.notify();
    }

    pub(crate) fn begin_regenerate_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let password = cx.new(|cx| InputState::new(window, cx).placeholder("Password"));
        self.security.form = Some(SecurityForm::Regenerate { password });
        self.security.generation = self.security.generation.wrapping_add(1);
        self.reset_security_feedback();
        cx.notify();
    }

    pub(crate) fn begin_rotate_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let password = cx.new(|cx| InputState::new(window, cx).placeholder("Password"));
        self.security.form = Some(SecurityForm::Rotate { password });
        self.security.generation = self.security.generation.wrapping_add(1);
        self.reset_security_feedback();
        cx.notify();
    }

    pub(crate) fn cancel_security_form(&mut self, cx: &mut Context<Self>) {
        self.security.form = None;
        self.security.generation = self.security.generation.wrapping_add(1);
        self.reset_security_feedback();
        cx.notify();
    }

    pub(crate) fn submit_security(&mut self, cx: &mut Context<Self>) {
        if self.security.submitting {
            return;
        }
        let Some(form) = self.security.form.as_ref() else {
            return;
        };
        let (command, intent, empty, mismatch) = match form {
            SecurityForm::Password { current, new, confirm } => {
                let current = current.read(cx).value().to_string();
                let new = new.read(cx).value().to_string();
                let confirm = confirm.read(cx).value().to_string();
                let empty = current.is_empty() || new.is_empty() || confirm.is_empty();
                let mismatch = !empty && new != confirm;
                (
                    Command::ChangePassword {
                        current_password: SecretString::new(current),
                        new_password: SecretString::new(new),
                    },
                    Intent::ChangePassword,
                    empty,
                    mismatch,
                )
            }
            SecurityForm::Regenerate { password } => {
                let password = password.read(cx).value().to_string();
                let empty = password.is_empty();
                (
                    Command::RegenerateRecoveryKeys { password: SecretString::new(password) },
                    Intent::RegenerateRecoveryKeys,
                    empty,
                    false,
                )
            }
            SecurityForm::Rotate { password } => {
                let password = password.read(cx).value().to_string();
                let empty = password.is_empty();
                (
                    Command::RotateVaultKey { password: SecretString::new(password) },
                    Intent::RotateVaultKey,
                    empty,
                    false,
                )
            }
        };
        self.security.empty = empty;
        self.security.mismatch = mismatch;
        self.security.field_error = None;
        self.security.failure = None;
        if empty || mismatch {
            cx.notify();
            return;
        }
        self.security.submitting = true;
        let request_id = self.submit(command, intent, cx);
        if let Some(request_id) = request_id {
            self.security_requests.insert(request_id, self.security.generation);
        }
        cx.notify();
    }

    pub(crate) fn show_recovery_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.recovery.is_some() && !self.recovery_dialog_open {
            self.recovery_dialog_open = true;
            self.open_recovery_dialog(window, cx);
        }
    }

    pub(crate) fn finish_security(&mut self, notice: &'static str) {
        self.security.form = None;
        self.security.submitting = false;
        self.security.empty = false;
        self.security.mismatch = false;
        self.security.field_error = None;
        self.security.failure = None;
        self.security.notice = Some(notice);
    }

    fn failure_message(&self) -> Option<&'static str> {
        self.security.failure.as_ref().map(Failure::message)
    }

    pub(crate) fn render_security(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let mut view =
            v_flex().gap_3().p_4().size_full().child(Label::new("Security").id("security-title"));
        view = view.child(self.render_recovery_summary());
        if self.recovery.is_some() {
            view = view.child(
                div()
                    .id("security-pending")
                    .test_support()
                    .gap_2()
                    .child(Alert::warning(
                        "security-pending-alert",
                        "Recovery keys are waiting to be saved. Saving them removes the old set.",
                    ))
                    .child(
                        Button::new("security-show-keys")
                            .outline()
                            .label("Show recovery keys")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.show_recovery_keys(window, cx);
                            })),
                    ),
            );
        }
        if let Some(notice) = self.security.notice {
            view = view.child(Label::new(notice).id("security-notice"));
        }
        if let Some(message) = self.failure_message() {
            view = view.child(Alert::error("security-error", SharedString::from(message)));
        }
        let form = match &self.security.form {
            None => {
                view = view
                    .child(Label::new("Password").id("security-password-title"))
                    .child(
                        Button::new("security-change-password")
                            .outline()
                            .label("Change password")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.begin_change_password(window, cx);
                            })),
                    )
                    .child(Label::new("Recovery keys").id("security-recovery-title"))
                    .child(
                        Button::new("security-regenerate")
                            .outline()
                            .label("Regenerate recovery keys")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.begin_regenerate_keys(window, cx);
                            })),
                    )
                    .child(Label::new("Vault key").id("security-key-title"))
                    .child(
                        Button::new("security-rotate")
                            .outline()
                            .label("Rotate vault key")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.begin_rotate_key(window, cx);
                            })),
                    );
                None
            }
            Some(SecurityForm::Password { current, new, confirm }) => Some(
                v_flex()
                    .gap_2()
                    .child(Label::new("Change password").id("security-form-title"))
                    .child(
                        Input::new(current)
                            .id("security-current-password")
                            .content_type(InputContentType::Password)
                            .mask_toggle(),
                    )
                    .child(
                        Input::new(new)
                            .id("security-new-password")
                            .content_type(InputContentType::Password),
                    )
                    .child(
                        Input::new(confirm)
                            .id("security-confirm-password")
                            .content_type(InputContentType::Password),
                    )
                    .child(self.security_actions(cx, "security-change-submit")),
            ),
            Some(SecurityForm::Regenerate { password }) => Some(
                v_flex()
                    .gap_2()
                    .child(Label::new("Regenerate recovery keys").id("security-form-title"))
                    .child(
                        Input::new(password)
                            .id("security-regenerate-password")
                            .content_type(InputContentType::Password)
                            .mask_toggle(),
                    )
                    .child(self.security_actions(cx, "security-regenerate-submit")),
            ),
            Some(SecurityForm::Rotate { password }) => Some(
                v_flex()
                    .gap_2()
                    .child(Label::new("Rotate vault key").id("security-form-title"))
                    .child(
                        Label::new(
                            "Local metadata is re-encrypted and old-key snapshots and copies are deleted. File keys do not change, and old snapshots that still exist remain readable with the old key. Save the new keys that appear next.",
                        )
                        .id("security-rotate-warning"),
                    )
                    .child(
                        Input::new(password)
                            .id("security-rotate-password")
                            .content_type(InputContentType::Password)
                            .mask_toggle(),
                    )
                    .child(self.security_actions(cx, "security-rotate-submit")),
            ),
        };
        if self.security.empty {
            view = view.child(Label::new("Enter the required passwords.").id("security-empty"));
        }
        if self.security.mismatch {
            view =
                view.child(Label::new("The new passwords do not match.").id("security-mismatch"));
        }
        if let Some(message) = self.security.field_error {
            view = view.child(Label::new(message).id("security-field-error"));
        }
        if let Some(form) = form {
            view = view.child(form);
        }
        view.into_any_element()
    }

    fn security_actions(
        &self,
        cx: &mut Context<Self>,
        submit_id: &'static str,
    ) -> impl IntoElement {
        h_flex()
            .gap_2()
            .child(
                Button::new(submit_id)
                    .primary()
                    .label("Submit")
                    .loading(self.security.submitting)
                    .disabled(self.security.submitting)
                    .on_click(cx.listener(|this, _, _, cx| this.submit_security(cx))),
            )
            .child(
                Button::new("security-form-cancel")
                    .ghost()
                    .label("Cancel")
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_security_form(cx))),
            )
    }
}
