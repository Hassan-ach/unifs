use super::prelude::*;
use super::{Intent, Workspace};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OperationState {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl OperationState {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Pending => "Pending",
            Self::Running => "Running",
            Self::Completed => "Completed",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
        }
    }
}

pub(crate) struct UiOperation {
    pub request_id: RequestId,
    pub kind: CommandKind,
    pub label: String,
    pub state: OperationState,
    pub progress: Option<Progress>,
    pub started: Timestamp,
    pub failure: Option<&'static str>,
}

impl UiOperation {
    pub(crate) fn is_active(&self) -> bool {
        matches!(self.state, OperationState::Pending | OperationState::Running)
    }

    pub(crate) fn is_transfer(&self) -> bool {
        matches!(self.kind, CommandKind::UploadFiles | CommandKind::DownloadFile)
    }
}

/// The encryption choice for one upload batch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum UploadEncryption {
    #[default]
    Default,
    Encrypted,
    Plain,
}

impl UploadEncryption {
    pub(crate) fn override_value(self) -> Option<types::EncryptionMode> {
        match self {
            Self::Default => None,
            Self::Encrypted => Some(types::EncryptionMode::Encrypted),
            Self::Plain => Some(types::EncryptionMode::Plain),
        }
    }
}

/// A picked upload batch waiting for confirmation.
pub(crate) struct UploadSelection {
    pub parent_id: types::NodeId,
    pub paths: Vec<std::path::PathBuf>,
    pub sizes: Vec<Option<u64>>,
    pub encryption: UploadEncryption,
    pub submitting: bool,
    pub failure: Option<Failure>,
}

impl UploadSelection {
    pub(crate) fn total_bytes(&self) -> Option<u64> {
        self.sizes.iter().try_fold(0_u64, |total, size| size.map(|size| total.saturating_add(size)))
    }

    pub(crate) fn summary(&self) -> String {
        let count = self.paths.len();
        let files = if count == 1 { "1 file".to_owned() } else { format!("{count} files") };
        match self.total_bytes() {
            Some(total) => format!("{files} · {}", crate::dashboard::format_bytes(total)),
            None => format!("{files} · size unavailable"),
        }
    }
}

pub(crate) fn label_for(command: &Command) -> String {
    match command {
        Command::ConnectAccount { reconnect_account_id: Some(_), .. } => {
            "Reconnect account".to_owned()
        }
        Command::ConnectAccount { .. } => "Connect account".to_owned(),
        Command::DisconnectAccount { .. } => "Disconnect account".to_owned(),
        Command::RemoveAccount { .. } => "Remove account".to_owned(),
        Command::CreateVault { .. } => "Create vault".to_owned(),
        Command::UnlockVault { .. } => "Unlock vault".to_owned(),
        Command::UnlockWithRecoveryKey { .. } => "Unlock with recovery key".to_owned(),
        Command::ChangePassword { .. } => "Change password".to_owned(),
        Command::RegenerateRecoveryKeys { .. } => "Regenerate recovery keys".to_owned(),
        Command::ConfirmRecoveryKeysSaved => "Confirm recovery keys".to_owned(),
        Command::AcknowledgeRecoveryKeys => "Acknowledge recovery keys".to_owned(),
        Command::RotateVaultKey { .. } => "Rotate vault key".to_owned(),
        Command::UploadFiles { paths, .. } => match paths.len() {
            1 => "Upload 1 file".to_owned(),
            count => format!("Upload {count} files"),
        },
        Command::DownloadFile { .. } => "Download file".to_owned(),
        Command::CreateFolder { .. } => "Create folder".to_owned(),
        Command::Rename { .. } => "Rename".to_owned(),
        Command::Move { .. } => "Move".to_owned(),
        Command::Delete { .. } => "Delete".to_owned(),
        Command::SetEncryptionDefault { .. } => "Set encryption default".to_owned(),
        Command::CancelOperation { .. } => "Cancel operation".to_owned(),
        Command::LabelOperation { .. } => "Label operation".to_owned(),
    }
}

pub(crate) fn progress_text(progress: Option<&Progress>) -> String {
    let Some(progress) = progress else {
        return "Starting".to_owned();
    };
    let completed = match progress.unit {
        protocol::ProgressUnit::Bytes => crate::dashboard::format_bytes(progress.completed),
        _ => progress.completed.to_string(),
    };
    match progress.total {
        Some(total) => {
            let total = match progress.unit {
                protocol::ProgressUnit::Bytes => crate::dashboard::format_bytes(total),
                _ => total.to_string(),
            };
            format!("{completed} of {total}")
        }
        None => completed,
    }
}

impl Workspace {
    pub(crate) fn begin_upload(&mut self, cx: &mut Context<Self>) {
        self.files.notice = None;
        let Some(parent_id) = self.files.folder else {
            return;
        };
        let dialogs = self.ports.dialogs().clone();
        let picked = dialogs.pick_files(cx);
        let task = cx.spawn(async move |this, cx| {
            let picked = picked.await;
            let _ = this.update(cx, |this, cx| this.apply_upload_pick(parent_id, picked, cx));
        });
        self.push_task(task);
    }

    fn apply_upload_pick(
        &mut self,
        parent_id: types::NodeId,
        picked: Result<Option<Vec<std::path::PathBuf>>, crate::Error>,
        cx: &mut Context<Self>,
    ) {
        match picked {
            Ok(None) => {}
            Ok(Some(paths)) if paths.is_empty() => {}
            Ok(Some(paths)) => {
                let metadata = self.ports.metadata().cloned();
                let sizes = paths
                    .iter()
                    .map(|path| metadata.as_ref().and_then(|metadata| metadata.size(path)))
                    .collect();
                self.upload = Some(UploadSelection {
                    parent_id,
                    paths,
                    sizes,
                    encryption: UploadEncryption::Default,
                    submitting: false,
                    failure: None,
                });
                cx.notify();
            }
            Err(error) => self.show_notice(true, error.message(), cx),
        }
    }

    pub(crate) fn set_upload_encryption(
        &mut self,
        encryption: UploadEncryption,
        cx: &mut Context<Self>,
    ) {
        if let Some(upload) = self.upload.as_mut() {
            upload.encryption = encryption;
            cx.notify();
        }
    }

    pub(crate) fn cancel_upload(&mut self, cx: &mut Context<Self>) {
        self.upload = None;
        cx.notify();
    }

    pub(crate) fn submit_upload(&mut self, cx: &mut Context<Self>) {
        let Some(upload) = self.upload.as_ref() else {
            return;
        };
        if upload.submitting {
            return;
        }
        let parent_id = upload.parent_id;
        let paths = upload.paths.clone();
        let encryption = upload.encryption.override_value();
        if let Some(upload) = self.upload.as_mut() {
            upload.submitting = true;
            upload.failure = None;
        }
        self.submit(Command::UploadFiles { parent_id, paths, encryption }, Intent::Upload, cx);
        cx.notify();
    }

    pub(crate) fn render_upload_form(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        let upload = self.upload.as_ref()?;
        let this = cx.entity().downgrade();
        let option = |id: &'static str, label: &'static str, value: UploadEncryption| {
            let this = this.clone();
            Radio::new(id).label(label).checked(upload.encryption == value).on_click(
                move |checked, _, cx| {
                    if *checked {
                        let _ = this.update(cx, |this, cx| this.set_upload_encryption(value, cx));
                    }
                },
            )
        };
        let mut form = v_flex()
            .gap_2()
            .p_3()
            .border_1()
            .border_color(cx.theme().border)
            .child(
                FormField::new("Files")
                    .id("files-upload-files")
                    .child(Label::new(upload.summary()).id("files-upload-size")),
            )
            .child(
                FormField::new("Encryption")
                    .id("files-upload-encryption")
                    .description("Use the vault default unless this batch needs a different mode.")
                    .child(
                        v_flex()
                            .gap_1()
                            .child(option(
                                "files-upload-default",
                                "Use vault default",
                                UploadEncryption::Default,
                            ))
                            .child(option(
                                "files-upload-encrypt",
                                "Encrypt these files",
                                UploadEncryption::Encrypted,
                            ))
                            .child(option(
                                "files-upload-plain",
                                "Store these files unencrypted",
                                UploadEncryption::Plain,
                            )),
                    ),
            );
        if let Some(failure) = upload.failure.as_ref() {
            form = form
                .child(Alert::error("files-upload-error", SharedString::from(failure.message())));
        }
        form = form.child(
            h_flex()
                .gap_2()
                .child(
                    Button::new("files-upload-submit")
                        .primary()
                        .label("Upload")
                        .loading(upload.submitting)
                        .disabled(upload.submitting)
                        .on_click(cx.listener(|this, _, _, cx| this.submit_upload(cx))),
                )
                .child(
                    Button::new("files-upload-cancel")
                        .ghost()
                        .label("Cancel")
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_upload(cx))),
                ),
        );
        Some(form.into_any_element())
    }

    pub(crate) fn begin_download(&mut self, cx: &mut Context<Self>) {
        self.files.notice = None;
        let Some(entry) = self.selected_entry() else {
            return;
        };
        if entry.kind != types::NodeKind::File {
            return;
        }
        let file_id = entry.node_id;
        let dialogs = self.ports.dialogs().clone();
        let picked = dialogs.pick_save_path(cx, &entry.name);
        let task = cx.spawn(async move |this, cx| {
            let picked = picked.await;
            let _ = this.update(cx, |this, cx| this.apply_download_pick(file_id, picked, cx));
        });
        self.push_task(task);
    }

    fn apply_download_pick(
        &mut self,
        file_id: types::NodeId,
        picked: Result<Option<std::path::PathBuf>, crate::Error>,
        cx: &mut Context<Self>,
    ) {
        match picked {
            Ok(None) => {}
            Ok(Some(destination)) => {
                self.submit(
                    Command::DownloadFile { file_id, destination },
                    Intent::Download(file_id),
                    cx,
                );
            }
            Err(error) => self.show_notice(true, error.message(), cx),
        }
    }

    pub(crate) fn cancel_operation(&mut self, request_id: RequestId, cx: &mut Context<Self>) {
        let local_active = self.operations.iter().any(|operation| {
            operation.request_id == request_id && operation.is_active() && operation.is_transfer()
        });
        let remote_active = self.remote_operations.iter().any(|operation| {
            operation.request_id == request_id
                && matches!(
                    operation.state,
                    protocol::OperationState::Pending | protocol::OperationState::Running
                )
                && matches!(
                    operation.kind,
                    protocol::OperationKind::UploadFiles | protocol::OperationKind::DownloadFile
                )
        });
        if !local_active && !remote_active {
            return;
        }
        self.activity_failure = None;
        self.submit(
            Command::CancelOperation { target_request_id: request_id },
            Intent::CancelOperation(request_id),
            cx,
        );
    }

    pub(crate) fn record_operation(&mut self, request_id: RequestId, command: &Command) {
        let started = self.ports.clock().now().unwrap_or(Timestamp { unix_ms: 0 });
        self.operations.push(UiOperation {
            request_id,
            kind: command.kind(),
            label: label_for(command),
            state: OperationState::Pending,
            progress: None,
            started,
            failure: None,
        });
        let excess = self.operations.len().saturating_sub(100);
        if excess > 0 {
            self.operations.drain(0..excess);
        }
    }

    pub(crate) fn set_operation_state(
        &mut self,
        request_id: RequestId,
        state: OperationState,
        failure: Option<&'static str>,
    ) {
        if let Some(operation) =
            self.operations.iter_mut().find(|operation| operation.request_id == request_id)
        {
            operation.state = state;
            operation.failure = failure;
        }
    }

    pub(crate) fn observe_progress(&mut self, request_id: RequestId, progress: Progress) {
        if let Some(operation) =
            self.operations.iter_mut().find(|operation| operation.request_id == request_id)
        {
            operation.state = OperationState::Running;
            operation.progress = Some(progress);
        }
    }

    pub(crate) fn active_operations(&self) -> impl Iterator<Item = &UiOperation> {
        self.operations.iter().filter(|operation| operation.is_active())
    }

    pub(crate) fn active_transfers(&self) -> impl Iterator<Item = &UiOperation> {
        self.active_operations().filter(|operation| operation.is_transfer())
    }

    pub(crate) fn active_operation_count(&self) -> usize {
        self.active_operations().count()
    }

    pub(crate) fn latest_progress_line(&self) -> Option<String> {
        let operation = self.operations.iter().rev().find(|operation| operation.is_active())?;
        Some(format!("{} {}", operation.label, progress_text(operation.progress.as_ref())))
    }

    pub(crate) fn show_notice(&mut self, error: bool, message: &str, cx: &mut Context<Self>) {
        self.files.notice = Some(message.to_owned());
        self.files.notice_error = error;
        cx.notify();
    }

    pub(crate) fn load_file_flag(&mut self, file_id: types::NodeId, cx: &mut Context<Self>) {
        let bus = self.bus.clone();
        let generation = self.data_generation;
        let task = cx.spawn(async move |this, cx| {
            let reply = boot::query(&bus, Query::GetFile { file_id }).await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.data_generation {
                    return;
                }
                if let Ok(QueryResult::File(detail)) = reply {
                    if let Some(reason) = detail.flagged_reason {
                        this.dashboard.flag(file_id, reason);
                        this.refresh_files_table(cx);
                    }
                }
                cx.notify();
                cx.notify();
            });
        });
        self.push_task(task);
    }

    pub(crate) fn recover_from_overflow(&mut self, cx: &mut Context<Self>) {
        self.files_loaded = false;
        self.start_boot(cx);
    }

    pub(crate) fn mark_events_closed(&mut self, cx: &mut Context<Self>) {
        self.events_closed = true;
        cx.notify();
    }
}
