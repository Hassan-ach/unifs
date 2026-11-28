use super::prelude::*;
use super::{Intent, Workspace};

pub(crate) struct UiOperation {
    pub request_id: RequestId,
    pub label: String,
    pub progress: Option<Progress>,
}

pub(crate) fn progress_text(progress: Option<&Progress>) -> String {
    let Some(progress) = progress else {
        return "Starting".to_owned();
    };
    let completed = match progress.unit {
        unifs_protocol::ProgressUnit::Bytes => crate::dashboard::format_bytes(progress.completed),
        _ => progress.completed.to_string(),
    };
    match progress.total {
        Some(total) => {
            let total = match progress.unit {
                unifs_protocol::ProgressUnit::Bytes => crate::dashboard::format_bytes(total),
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
        match self.ports.dialogs().pick_files() {
            Ok(None) => {}
            Ok(Some(paths)) if paths.is_empty() => {}
            Ok(Some(paths)) => {
                let label = match paths.len() {
                    1 => "Uploading 1 file".to_owned(),
                    count => format!("Uploading {count} files"),
                };
                self.start_operation(
                    Command::UploadFiles { parent_id, paths, encryption: None },
                    Intent::Upload,
                    label,
                    cx,
                );
            }
            Err(error) => self.show_notice(true, error.message(), cx),
        }
    }

    pub(crate) fn begin_download(&mut self, cx: &mut Context<Self>) {
        self.files.notice = None;
        let Some(entry) = self.selected_entry() else {
            return;
        };
        if entry.kind != unifs_types::NodeKind::File {
            return;
        }
        match self.ports.dialogs().pick_save_path(&entry.name) {
            Ok(None) => {}
            Ok(Some(destination)) => {
                let label = format!("Downloading {}", entry.name);
                self.start_operation(
                    Command::DownloadFile { file_id: entry.node_id, destination },
                    Intent::Download(entry.node_id),
                    label,
                    cx,
                );
            }
            Err(error) => self.show_notice(true, error.message(), cx),
        }
    }

    fn start_operation(
        &mut self,
        command: Command,
        intent: Intent,
        label: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(request_id) = self.submit(command, intent, cx) {
            self.operations.push(UiOperation { request_id, label, progress: None });
            cx.notify();
        }
    }

    pub(crate) fn cancel_operation(&mut self, request_id: RequestId, cx: &mut Context<Self>) {
        self.submit(
            Command::CancelOperation { target_request_id: request_id },
            Intent::CancelOperation(request_id),
            cx,
        );
        cx.notify();
    }

    pub(crate) fn remove_operation(&mut self, request_id: RequestId) {
        self.operations.retain(|operation| operation.request_id != request_id);
    }

    pub(crate) fn observe_progress(&mut self, request_id: RequestId, progress: Progress) {
        if let Some(operation) =
            self.operations.iter_mut().find(|operation| operation.request_id == request_id)
        {
            operation.progress = Some(progress);
        }
    }

    pub(crate) fn show_notice(&mut self, error: bool, message: &str, cx: &mut Context<Self>) {
        self.files.notice = Some(message.to_owned());
        self.files.notice_error = error;
        cx.notify();
    }

    pub(crate) fn load_file_flag(&mut self, file_id: unifs_types::NodeId, cx: &mut Context<Self>) {
        let bus = self.bus.clone();
        let task = cx.spawn(async move |this, cx| {
            let reply = boot::query(&bus, Query::GetFile { file_id }).await;
            let _ = this.update(cx, |this, cx| {
                let reason = match reply {
                    Ok(QueryResult::File(detail)) => detail.flagged_reason,
                    _ => None,
                };
                this.dashboard
                    .flag(file_id, reason.unwrap_or(FlagReason::ProviderChecksumMismatch));
                this.refresh_files_table(cx);
                cx.notify();
            });
        });
        self.tasks.push(task);
    }
}
