use super::prelude::*;
use super::{Destination, Intent, Workspace};

impl Workspace {
    pub(crate) fn start_boot(&mut self, cx: &mut Context<Self>) {
        self.boot.begin();
        let bus = self.bus.clone();
        let generation = self.next_data_generation();
        let task = cx.spawn(async move |this, cx| {
            let loaded = boot::load(&bus).await;
            let _ = this.update(cx, |this, cx| {
                this.apply_boot(generation, loaded, cx);
            });
        });
        self.push_task(task);
    }

    pub(crate) fn apply_boot(
        &mut self,
        generation: u64,
        loaded: Result<boot::BootData, crate::state::Failure>,
        cx: &mut Context<Self>,
    ) {
        if generation != self.data_generation {
            return;
        }
        match loaded {
            Ok(data) => {
                self.boot.set_session(data.session);
                self.boot.set_accounts(data.accounts);
                self.accounts_failure = None;
                if data.session == protocol::SessionState::Locked {
                    self.focus_unlock_input(cx);
                }
                if data.session == protocol::SessionState::Unlocked {
                    self.focus_workspace(cx);
                    self.load_dashboard(cx);
                    if self.ui_state.destination() == Destination::Drive {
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
        let generation = self.data_generation;
        let task = cx.spawn(async move |this, cx| {
            let stats = boot::query(&bus, protocol::Query::GetStorageStats).await;
            let recovery = boot::query(&bus, protocol::Query::GetRecoveryStatus).await;
            let settings = boot::query(&bus, protocol::Query::GetSettings).await;
            let operations = boot::query(&bus, protocol::Query::GetOperations).await;
            let _ = this.update(cx, |this, cx| {
                this.apply_dashboard(generation, stats, recovery, settings, operations, cx);
            });
        });
        self.push_task(task);
    }

    pub(crate) fn apply_dashboard(
        &mut self,
        generation: u64,
        stats: Result<protocol::QueryResult, Failure>,
        recovery: Result<protocol::QueryResult, Failure>,
        settings: Result<protocol::QueryResult, Failure>,
        operations: Result<protocol::QueryResult, Failure>,
        cx: &mut Context<Self>,
    ) {
        if generation != self.data_generation {
            return;
        }
        let unexpected = || Failure::protocol(ProtocolError::QueryStreamClosed);
        let mut failure = None;
        match stats {
            Ok(protocol::QueryResult::StorageStats(report)) => {
                self.dashboard.stats = Some(report);
            }
            Ok(_) => failure = Some(unexpected()),
            Err(error) => failure = Some(error),
        }
        match recovery {
            Ok(protocol::QueryResult::RecoveryStatus(report)) => {
                self.dashboard.copies = Some((report.copies_present, report.copies_total));
                self.dashboard.acknowledged = Some(report.acknowledged);
            }
            Ok(_) => failure = failure.or_else(|| Some(unexpected())),
            Err(error) => failure = failure.or(Some(error)),
        }
        match operations {
            Ok(protocol::QueryResult::Operations(list)) => {
                self.remote_operations = list.operations;
            }
            Ok(_) => failure = failure.or_else(|| Some(unexpected())),
            Err(error) => failure = failure.or(Some(error)),
        }
        match settings {
            Ok(protocol::QueryResult::Settings(snapshot)) => {
                self.dashboard.encryption = Some(snapshot.encryption_default);
            }
            Ok(_) => failure = failure.or_else(|| Some(unexpected())),
            Err(error) => failure = failure.or(Some(error)),
        }
        self.dashboard.failure = failure;
        cx.notify();
    }

    pub(crate) fn cancel_connect(&mut self, cx: &mut Context<Self>) {
        let Some(target_request_id) = self.connect_request.take() else {
            return;
        };
        self.submit(
            Command::CancelOperation { target_request_id },
            Intent::CancelOperation(target_request_id),
            cx,
        );
        cx.notify();
    }

    pub(crate) fn connect_account(&mut self, cx: &mut Context<Self>) {
        if self.onboarding.is_connecting() {
            return;
        }
        self.onboarding.begin_connect();
        self.submit(
            Command::ConnectAccount { provider: self.ports.provider(), reconnect_account_id: None },
            Intent::ConnectAccount,
            cx,
        );
        cx.notify();
    }

    pub(crate) fn boot_reconnect(
        &mut self,
        account: &protocol::AccountSummary,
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

    pub(crate) fn begin_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let password = cx.new(|cx| InputState::new(window, cx).placeholder("Password"));
        let confirm = cx.new(|cx| InputState::new(window, cx).placeholder("Confirm password"));
        self.create = Some(CreateVault::new(password, confirm, EncryptionMode::Plain));
        let bus = self.bus.clone();
        let task = cx.spawn(async move |this, cx| {
            let settings = boot::query(&bus, protocol::Query::GetSettings).await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(protocol::QueryResult::Settings(snapshot)) = settings {
                    if let Some(form) = this.create.as_mut() {
                        form.encryption_default = snapshot.encryption_default;
                    }
                    cx.notify();
                }
            });
        });
        self.push_task(task);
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

    pub(crate) fn close_recovery_dialog(&mut self, cx: &mut Context<Self>) {
        if !self.recovery_dialog_open {
            return;
        }
        self.recovery_dialog_open = false;
        let window_handle = self.window_handle;
        let _ = cx.update_window(window_handle, |_, window, cx| {
            window.close_dialog(cx);
        });
    }

    pub(crate) fn focus_unlock_input(&mut self, cx: &mut Context<Self>) {
        let handle = self.unlock.password.read(cx).focus_handle(cx);
        let window_handle = self.window_handle;
        let _ = cx.update_window(window_handle, |_, window, cx| {
            window.focus(&handle, cx);
        });
    }

    pub(crate) fn focus_workspace(&mut self, cx: &mut Context<Self>) {
        let handle = self.focus_handle.clone();
        let window_handle = self.window_handle;
        let _ = cx.update_window(window_handle, |_, window, cx| {
            window.focus(&handle, cx);
        });
    }

    pub(crate) fn clear_unlock_input(&mut self, cx: &mut Context<Self>) {
        let password = self.unlock.password.clone();
        let window_handle = self.window_handle;
        // The window can be gone during shutdown; there is no input to clear then.
        let _ = cx.update_window(window_handle, |_, window, cx| {
            password.update(cx, |state, cx| state.set_value("", window, cx));
        });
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
        if recovery.is_acknowledgment() {
            self.submit(Command::AcknowledgeRecoveryKeys, Intent::AcknowledgeRecoveryKeys, cx);
        } else {
            self.submit(Command::ConfirmRecoveryKeysSaved, Intent::ConfirmRecoveryKeys, cx);
        }
        cx.notify();
    }

    pub(crate) fn present_recovery_keys(
        &mut self,
        keys: protocol::RecoveryKeySet,
        acknowledgment: bool,
        cx: &mut Context<Self>,
    ) {
        let dialog_keys = keys.clone();
        self.recovery = Some(if acknowledgment {
            RecoveryKeys::acknowledgment(keys)
        } else {
            RecoveryKeys::new(keys)
        });
        self.recovery_dialog_open = false;
        let confirming = false;
        let failure = None;
        let this = cx.entity().downgrade();
        let window_handle = self.window_handle;
        self.recovery_dialog_open = cx
            .update_window(window_handle, |_, window, cx| {
                build_recovery_dialog(
                    window,
                    cx,
                    dialog_keys,
                    acknowledgment,
                    confirming,
                    failure,
                    this.clone(),
                );
            })
            .is_ok();
    }

    pub(crate) fn open_recovery_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(recovery) = self.recovery.as_ref() else {
            return;
        };
        let keys = recovery.keys().clone();
        let acknowledging = recovery.is_acknowledgment();
        let confirming = recovery.is_confirming();
        let failure = recovery.failure().map(|failure| failure.message());
        let this = cx.entity().downgrade();
        build_recovery_dialog(window, cx, keys, acknowledging, confirming, failure, this);
        self.recovery_dialog_open = true;
    }
}

fn build_recovery_dialog(
    window: &mut Window,
    cx: &mut gpui_kit::App,
    keys: protocol::RecoveryKeySet,
    acknowledging: bool,
    confirming: bool,
    failure: Option<&'static str>,
    this: gpui_kit::WeakEntity<Workspace>,
) {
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
            content = content.child(Alert::error("recovery-error", SharedString::from(message)));
        }
        let confirm = Button::new("recovery-confirm")
            .primary()
            .label(if acknowledging { "Done" } else { "I saved the keys" })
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
