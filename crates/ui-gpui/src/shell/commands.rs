use super::prelude::*;
use super::{Intent, Workspace};

impl Workspace {
    pub(crate) fn submit(
        &mut self,
        command: Command,
        intent: Intent,
        cx: &mut Context<Self>,
    ) -> Option<RequestId> {
        let recorded = command.clone();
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
                self.push_task(task);
                self.record_operation(request_id, &recorded);
                if matches!(intent, Intent::ConnectAccount | Intent::ConnectMoreAccount) {
                    self.connect_request = Some(request_id);
                }
                Some(request_id)
            }
            Err(failure) => {
                match intent {
                    Intent::ConnectAccount => {
                        self.connect_request = None;
                        self.onboarding.fail(failure);
                    }
                    Intent::CreateVault => {
                        if let Some(form) = self.create.as_mut() {
                            form.submitting = false;
                            form.failure = Some(failure);
                        }
                    }
                    Intent::ConfirmRecoveryKeys | Intent::AcknowledgeRecoveryKeys => {
                        if let Some(recovery) = self.recovery.as_mut() {
                            recovery.fail(failure);
                        }
                    }
                    Intent::Unlock => {
                        self.unlock.submitting = false;
                        self.unlock.failure = Some(failure);
                    }
                    Intent::UnlockWithRecoveryKey => {
                        if let Some(form) = self.recovery_unlock.as_mut() {
                            form.submitting = false;
                            form.failure = Some(failure);
                        }
                    }
                    Intent::ConnectMoreAccount => {
                        self.connect_request = None;
                        self.accounts_failure = Some(failure);
                    }
                    Intent::DisconnectAccount(_) | Intent::RemoveAccount(_) => {
                        self.accounts_failure = Some(failure);
                    }
                    Intent::SetEncryption(_) => {
                        self.settings_saving = false;
                        self.settings_failure = Some(failure);
                    }
                    Intent::CreateFolder | Intent::Rename => {
                        if let Some(mutation) = self.mutation.as_mut() {
                            mutation.fail(failure);
                        }
                    }
                    Intent::Move => {
                        if let Some(picker) = self.move_picker.as_mut() {
                            picker.submitting = false;
                            picker.failure = Some(failure);
                        }
                    }
                    Intent::Delete(_) => self.files.failure = Some(failure),
                    Intent::Upload => {
                        if let Some(upload) = self.upload.as_mut() {
                            upload.submitting = false;
                            upload.failure = Some(failure.clone());
                        }
                        self.show_notice(true, failure.message(), cx);
                    }
                    Intent::Download(_) => {
                        self.show_notice(true, failure.message(), cx);
                    }
                    Intent::CancelOperation(_) => {}
                    Intent::ChangePassword
                    | Intent::RegenerateRecoveryKeys
                    | Intent::RotateVaultKey => {
                        self.security.submitting = false;
                        self.security.failure = Some(failure);
                    }
                }
                None
            }
        }
    }

    pub(crate) fn apply_request_event(
        &mut self,
        request_id: RequestId,
        event: RequestEvent,
        cx: &mut Context<Self>,
    ) {
        let intent = self.intents.get(&request_id).copied();
        match event {
            RequestEvent::Accepted => {
                self.set_operation_state(request_id, OperationState::Running, None);
            }
            RequestEvent::Progress(progress) => self.observe_progress(request_id, progress),
            RequestEvent::Completed(result) => {
                self.intents.remove(&request_id);
                let stale_security = matches!(
                    intent,
                    Some(
                        Intent::ChangePassword
                            | Intent::RegenerateRecoveryKeys
                            | Intent::RotateVaultKey
                    )
                ) && self
                    .security_requests
                    .get(&request_id)
                    .is_some_and(|generation| *generation != self.security.generation);
                self.security_requests.remove(&request_id);
                if let CommandResult::OperationCancelled { target_request_id } = &result {
                    self.set_operation_state(*target_request_id, OperationState::Cancelled, None);
                }
                self.set_operation_state(request_id, OperationState::Completed, None);
                if stale_security {
                    cx.notify();
                    return;
                }
                match (intent, result) {
                    (Some(Intent::ConnectAccount), CommandResult::AccountConnected { .. }) => {
                        self.connect_request = None;
                        self.onboarding.finish();
                        self.start_boot(cx);
                    }
                    (Some(Intent::ConnectAccount), _) => {
                        self.connect_request = None;
                        self.onboarding.finish();
                        self.onboarding.fail(Failure::protocol(ProtocolError::RequestStreamClosed));
                    }
                    (
                        Some(Intent::CreateVault),
                        CommandResult::VaultCreated { vault_id, recovery_keys, .. },
                    ) => {
                        self.session_vault = Some(vault_id);
                        self.create = None;
                        self.boot.set_session(protocol::SessionState::Unlocked);
                        if let Some(keys) = recovery_keys {
                            self.present_recovery_keys(keys, true, cx);
                        } else {
                            self.drop_ui_key_copies(cx);
                        }
                    }
                    (Some(Intent::CreateVault), _) => {
                        if let Some(form) = self.create.as_mut() {
                            form.submitting = false;
                            form.failure =
                                Some(Failure::protocol(ProtocolError::RequestStreamClosed));
                        }
                    }
                    (Some(Intent::ConfirmRecoveryKeys), CommandResult::RecoveryKeysConfirmed)
                    | (
                        Some(Intent::AcknowledgeRecoveryKeys),
                        CommandResult::RecoveryKeysAcknowledged,
                    ) => {
                        if let Some(recovery) = self.recovery.as_mut() {
                            recovery.finish();
                        }
                        self.drop_ui_key_copies(cx);
                        self.boot.set_session(protocol::SessionState::Unlocked);
                    }
                    (Some(Intent::ConfirmRecoveryKeys | Intent::AcknowledgeRecoveryKeys), _) => {
                        if let Some(recovery) = self.recovery.as_mut() {
                            recovery.fail(Failure::protocol(ProtocolError::RequestStreamClosed));
                        }
                    }
                    (
                        Some(Intent::Unlock),
                        CommandResult::VaultUnlocked {
                            vault_id,
                            envelope_revision,
                            method,
                            recovery_keys,
                        },
                    ) => {
                        self.session_vault = Some(vault_id);
                        self.envelope_revision = Some(envelope_revision);
                        self.session_method = Some(method);
                        self.unlock.submitting = false;
                        self.unlock.empty = false;
                        self.unlock.field_error = None;
                        self.unlock.failure = None;
                        self.clear_unlock_input(cx);
                        if let Some(keys) = recovery_keys {
                            self.present_recovery_keys(keys, false, cx);
                        }
                        self.boot.set_session(protocol::SessionState::Unlocked);
                    }
                    (Some(Intent::Unlock), _) => {
                        self.unlock.submitting = false;
                        self.unlock.failure =
                            Some(Failure::protocol(ProtocolError::RequestStreamClosed));
                    }
                    (
                        Some(Intent::UnlockWithRecoveryKey),
                        CommandResult::VaultUnlocked {
                            vault_id,
                            envelope_revision,
                            method,
                            recovery_keys,
                        },
                    ) => {
                        self.session_vault = Some(vault_id);
                        self.envelope_revision = Some(envelope_revision);
                        self.session_method = Some(method);
                        self.recovery_unlock = None;
                        if let Some(keys) = recovery_keys {
                            self.present_recovery_keys(keys, false, cx);
                        } else {
                            self.drop_ui_key_copies(cx);
                        }
                        self.boot.set_session(protocol::SessionState::Unlocked);
                    }
                    (Some(Intent::UnlockWithRecoveryKey), _) => {
                        if let Some(form) = self.recovery_unlock.as_mut() {
                            form.submitting = false;
                            form.failure =
                                Some(Failure::protocol(ProtocolError::RequestStreamClosed));
                        }
                    }
                    (Some(Intent::ConnectMoreAccount), CommandResult::AccountConnected { .. }) => {
                        self.connect_request = None;
                        self.accounts_notice = None;
                        self.onboarding.finish();
                        self.start_boot(cx);
                    }
                    (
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
                        self.settings_draft = None;
                        self.settings_saving = false;
                        self.settings_failure = None;
                    }
                    (Some(Intent::SetEncryption(_)), _) => {
                        self.settings_saving = false;
                        self.settings_failure =
                            Some(Failure::protocol(ProtocolError::RequestStreamClosed));
                    }
                    (Some(Intent::CreateFolder), CommandResult::FolderCreated { .. })
                    | (Some(Intent::Rename), CommandResult::Renamed { .. }) => {
                        self.mutation = None;
                        self.refresh_listing(cx);
                    }
                    (Some(Intent::Move), CommandResult::Moved { .. }) => {
                        self.move_picker = None;
                        self.refresh_listing(cx);
                    }
                    (Some(Intent::Delete(_)), CommandResult::Deleted { .. }) => {
                        self.files.incomplete_delete = None;
                        self.refresh_listing(cx);
                    }
                    (Some(Intent::CreateFolder | Intent::Rename), _) => {
                        if let Some(mutation) = self.mutation.as_mut() {
                            mutation.fail(Failure::protocol(ProtocolError::RequestStreamClosed));
                        }
                    }
                    (Some(Intent::Move), _) => {
                        if let Some(picker) = self.move_picker.as_mut() {
                            picker.submitting = false;
                            picker.failure =
                                Some(Failure::protocol(ProtocolError::RequestStreamClosed));
                        }
                    }
                    (Some(Intent::Delete(node_id)), _) => {
                        self.files.incomplete_delete = Some(node_id);
                        self.files.failure =
                            Some(Failure::protocol(ProtocolError::RequestStreamClosed));
                    }
                    (Some(Intent::Upload), CommandResult::UploadCompleted { .. }) => {
                        self.upload = None;
                        self.refresh_listing(cx);
                        self.show_notice(false, "Upload complete.", cx);
                    }
                    (
                        Some(Intent::Upload | Intent::Download(_)),
                        CommandResult::OperationCancelled { .. },
                    ) => {}
                    (
                        Some(Intent::Download(_)),
                        CommandResult::DownloadCompleted { bytes_written, .. },
                    ) => {
                        let message =
                            format!("Downloaded {}.", dashboard::format_bytes(bytes_written));
                        self.show_notice(false, &message, cx);
                    }
                    (
                        Some(Intent::CancelOperation(target)),
                        CommandResult::OperationCancelled { .. },
                    ) => {
                        if let Some(operation) = self
                            .remote_operations
                            .iter_mut()
                            .find(|operation| operation.request_id == target)
                        {
                            operation.state = protocol::OperationState::Cancelled;
                        }
                    }
                    (Some(Intent::Upload | Intent::Download(_)), _) => {
                        let failure = Failure::protocol(ProtocolError::RequestStreamClosed);
                        if let Some(upload) = self.upload.as_mut() {
                            upload.submitting = false;
                            upload.failure = Some(failure.clone());
                        }
                        self.set_operation_state(
                            request_id,
                            OperationState::Failed,
                            Some(failure.message()),
                        );
                        self.show_notice(true, failure.message(), cx);
                    }
                    (
                        Some(Intent::ChangePassword),
                        CommandResult::PasswordChanged { envelope_revision },
                    ) => {
                        self.envelope_revision = Some(envelope_revision);
                        self.finish_security("Password changed.");
                    }
                    (
                        Some(Intent::RegenerateRecoveryKeys),
                        CommandResult::RecoveryKeysRegenerated { keys },
                    ) => {
                        self.finish_security("Recovery keys regenerated.");
                        self.present_recovery_keys(keys, false, cx);
                    }
                    (
                        Some(Intent::RotateVaultKey),
                        CommandResult::VaultKeyRotated { envelope_revision, recovery_keys, .. },
                    ) => {
                        self.envelope_revision = Some(envelope_revision);
                        self.finish_security("Vault key rotated.");
                        if let Some(keys) = recovery_keys {
                            self.present_recovery_keys(keys, true, cx);
                        }
                    }
                    (
                        Some(
                            Intent::ChangePassword
                            | Intent::RegenerateRecoveryKeys
                            | Intent::RotateVaultKey,
                        ),
                        _,
                    ) => {
                        self.security.submitting = false;
                        self.security.failure =
                            Some(Failure::protocol(ProtocolError::RequestStreamClosed));
                    }
                    _ => {}
                }
            }
            RequestEvent::Failed(error) => {
                self.intents.remove(&request_id);
                let stale_security = matches!(
                    intent,
                    Some(
                        Intent::ChangePassword
                            | Intent::RegenerateRecoveryKeys
                            | Intent::RotateVaultKey
                    )
                ) && self
                    .security_requests
                    .get(&request_id)
                    .is_some_and(|generation| *generation != self.security.generation);
                self.security_requests.remove(&request_id);
                let cancelled = error.code.as_str() == "app.operation.cancelled";
                self.set_operation_state(
                    request_id,
                    if cancelled { OperationState::Cancelled } else { OperationState::Failed },
                    Some(catalog::message_for(&error)),
                );
                if stale_security {
                    cx.notify();
                    return;
                }
                match intent {
                    Some(Intent::ConnectAccount) => {
                        self.connect_request = None;
                        if error.code.as_str() == "app.operation.cancelled" {
                            self.onboarding.cancelled();
                        } else {
                            self.onboarding.fail(Failure::Bus(Box::new(error)));
                        }
                    }
                    Some(Intent::CreateVault) => {
                        if let Some(form) = self.create.as_mut() {
                            form.submitting = false;
                            form.failure = Some(Failure::Bus(Box::new(error)));
                        }
                    }
                    Some(Intent::ConfirmRecoveryKeys | Intent::AcknowledgeRecoveryKeys) => {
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
                    Some(Intent::UnlockWithRecoveryKey) => {
                        if let Some(form) = self.recovery_unlock.as_mut() {
                            form.submitting = false;
                            if error.code.as_str().starts_with("app.recovery.") {
                                form.key_error = Some(catalog::message_for(&error));
                            } else {
                                form.failure = Some(Failure::Bus(Box::new(error)));
                            }
                        }
                    }
                    Some(Intent::ConnectMoreAccount) => {
                        self.connect_request = None;
                        self.onboarding.finish();
                        if error.code.as_str() == "app.operation.cancelled" {
                            self.accounts_notice = Some("Connection cancelled. Try again.");
                        } else {
                            self.accounts_failure = Some(Failure::Bus(Box::new(error)));
                        }
                    }
                    Some(Intent::DisconnectAccount(_) | Intent::RemoveAccount(_)) => {
                        self.accounts_failure = Some(Failure::Bus(Box::new(error)));
                    }
                    Some(Intent::SetEncryption(_)) => {
                        self.settings_saving = false;
                        self.settings_failure = Some(Failure::Bus(Box::new(error)));
                    }
                    Some(Intent::CreateFolder | Intent::Rename) => {
                        if let Some(mutation) = self.mutation.as_mut() {
                            mutation.fail(Failure::Bus(Box::new(error)));
                        }
                    }
                    Some(Intent::Move) => {
                        if let Some(picker) = self.move_picker.as_mut() {
                            picker.submitting = false;
                            picker.failure = Some(Failure::Bus(Box::new(error)));
                        }
                    }
                    Some(Intent::Delete(node_id)) => {
                        self.files.incomplete_delete = Some(node_id);
                        self.files.failure = Some(Failure::Bus(Box::new(error)));
                    }
                    Some(Intent::Upload) => {
                        self.show_notice(true, catalog::message_for(&error), cx);
                    }
                    Some(Intent::Download(file_id)) => {
                        if error.code.as_str() == "app.operation.cancelled" {
                            self.show_notice(false, "Download cancelled.", cx);
                        } else {
                            self.show_notice(true, catalog::message_for(&error), cx);
                            if error.kind == types::ErrorKind::Integrity
                                || error.code.as_str() == "app.file.flagged"
                            {
                                self.load_file_flag(file_id, cx);
                            }
                        }
                    }
                    Some(Intent::CancelOperation(target)) => {
                        self.activity_failure = Some(Failure::Bus(Box::new(error)));
                        if let Some(operation) = self
                            .remote_operations
                            .iter_mut()
                            .find(|operation| operation.request_id == target)
                        {
                            operation.state = protocol::OperationState::Failed;
                        }
                    }
                    Some(Intent::ChangePassword) => {
                        if error.code.as_str() == "app.vault.invalid_password" {
                            self.security.submitting = false;
                            self.security.field_error = Some(catalog::message_for(&error));
                        } else {
                            self.finish_security(
                                "Password change may have succeeded. Try your new password first, then your old one.",
                            );
                        }
                    }
                    Some(Intent::RegenerateRecoveryKeys | Intent::RotateVaultKey) => {
                        self.security.submitting = false;
                        if error.code.as_str() == "app.vault.invalid_password" {
                            self.security.field_error = Some(catalog::message_for(&error));
                        } else {
                            self.security.failure = Some(Failure::Bus(Box::new(error)));
                        }
                    }
                    None => {}
                }
            }
        }
        cx.notify();
    }
}
