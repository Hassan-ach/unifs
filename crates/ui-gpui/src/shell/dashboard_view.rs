use super::prelude::*;
use super::Workspace;
use gpui_kit::component::dialog::DialogFooter;

impl Workspace {
    /// Activity destination: authoritative operations only.
    pub(crate) fn render_activity(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let now = self.ports.clock().now().unwrap_or(Timestamp { unix_ms: 0 });
        let mut activity = v_flex().gap_2();
        if !self.remote_operations.is_empty() {
            for operation in &self.remote_operations {
                let request_id = operation.request_id;
                let active = matches!(
                    operation.state,
                    protocol::OperationState::Pending | protocol::OperationState::Running
                );
                let transfer = matches!(
                    operation.kind,
                    protocol::OperationKind::UploadFiles | protocol::OperationKind::DownloadFile
                );
                let failure = self
                    .operations
                    .iter()
                    .find(|local| local.request_id == request_id)
                    .and_then(|local| local.failure);
                let mut row = h_flex()
                    .id(format!("activity-{request_id}"))
                    .test_support()
                    .gap_3()
                    .items_center()
                    .child(Label::new(kind_label(operation.kind)))
                    .child(
                        Label::new(state_label(operation.state))
                            .id(format!("activity-state-{request_id}")),
                    )
                    .child(
                        Label::new(super::transfers::progress_text(Some(&operation.progress)))
                            .id(format!("activity-progress-{request_id}")),
                    );
                if let Some(failure) = failure {
                    row = row.child(Label::new(failure).id(format!("activity-error-{request_id}")));
                }
                if active && transfer {
                    row = row.child(
                        Button::new(format!("activity-cancel-{request_id}"))
                            .outline()
                            .label("Cancel")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.cancel_operation(request_id, cx);
                            })),
                    );
                }
                let kind = kind_label(operation.kind);
                let state = state_label(operation.state);
                let progress = super::transfers::progress_text(Some(&operation.progress));
                row = row.child(
                    Button::new(format!("activity-details-{request_id}"))
                        .ghost()
                        .label("View details")
                        .on_click(move |_, window, cx| {
                            open_operation_details(
                                request_id,
                                kind,
                                state,
                                progress.clone(),
                                failure,
                                window,
                                cx,
                            );
                        }),
                );
                activity = activity.child(row);
            }
        } else {
            for operation in self.operations.iter().rev() {
                let request_id = operation.request_id;
                let mut row = h_flex()
                    .id(format!("activity-{request_id}"))
                    .test_support()
                    .gap_3()
                    .items_center()
                    .child(Label::new(operation.label.clone()))
                    .child(
                        Label::new(operation.state.label())
                            .id(format!("activity-state-{request_id}")),
                    )
                    .child(
                        Label::new(super::transfers::progress_text(operation.progress.as_ref()))
                            .id(format!("activity-progress-{request_id}")),
                    )
                    .child(
                        Label::new(format!(
                            "Started {} ago",
                            crate::state::sync::duration_label(
                                now.unix_ms - operation.started.unix_ms
                            )
                        ))
                        .id(format!("activity-started-{request_id}")),
                    );
                if let Some(failure) = operation.failure {
                    row = row.child(Label::new(failure).id(format!("activity-error-{request_id}")));
                }
                if operation.is_active() && operation.is_transfer() {
                    row = row.child(
                        Button::new(format!("activity-cancel-{request_id}"))
                            .outline()
                            .label("Cancel")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.cancel_operation(request_id, cx);
                            })),
                    );
                }
                activity = activity.child(row);
            }
        }
        if self.remote_operations.is_empty() && self.operations.is_empty() {
            activity =
                activity.child(Label::new("No operations in this session.").id("activity-empty"));
        }
        let mut view = v_flex().gap_4().p_6().child(Label::new("Activity").id("activity-title"));
        if let Some(failure) = self.activity_failure.as_ref() {
            view = view.child(div().id("activity-failure").test_support().child(Alert::error(
                "activity-failure-alert",
                SharedString::from(failure.message()),
            )));
        }
        view = view.child(activity);
        if self.dashboard.stats.is_some() {
            view = view.child(div().id("activity-loaded").test_support());
        }
        view.into_any_element()
    }

    /// Storage summary for the Accounts destination.
    pub(crate) fn render_storage_summary(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let mut view = v_flex().gap_3();
        if let Some(failure) = self.dashboard.failure.as_ref() {
            view =
                view.child(Alert::error("accounts-error", SharedString::from(failure.message())));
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
        view = view.child(
            h_flex()
                .gap_3()
                .flex_wrap()
                .child(self.tile(cx, "accounts-stat-accounts", "Accounts", accounts.to_string()))
                .child(self.tile(cx, "accounts-stat-used", "Used", used))
                .child(self.tile(cx, "accounts-stat-available", "Available", available)),
        );
        if let Some(stats) = self.dashboard.stats.as_ref() {
            let mut rows = v_flex().gap_2();
            for (index, usage) in stats.accounts.iter().enumerate() {
                let role = self
                    .boot
                    .accounts()
                    .and_then(|accounts| {
                        accounts.iter().find(|account| account.account_id == usage.account_id)
                    })
                    .map_or_else(|| "-".to_owned(), |account| format!("{:?}", account.role));
                let capacity = usage.total_capacity_bytes.map_or_else(
                    || dashboard::format_bytes(usage.used_capacity_bytes),
                    |total| {
                        format!(
                            "{} of {}",
                            dashboard::format_bytes(usage.used_capacity_bytes),
                            dashboard::format_bytes(total)
                        )
                    },
                );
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
                        .child(Label::new(role))
                        .child(Label::new(capacity))
                        .child(Label::new(format!(
                            "{} reserved",
                            dashboard::format_bytes(usage.reserved_bytes)
                        ))),
                );
            }
            if stats.accounts.is_empty() {
                rows = rows.child(Label::new("No accounts are connected.").id("accounts-empty"));
            }
            view =
                view.child(Label::new("Per-account usage").id("accounts-usage-title")).child(rows);
        }
        let recovery_incomplete = self
            .dashboard
            .copies
            .or(self.recovery_present)
            .is_some_and(|(present, total)| present < total);
        if recovery_incomplete || self.recovery.is_some() {
            view = view.child(
                Button::new("accounts-security-link")
                    .outline()
                    .label("Review recovery in Security")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.select(super::Destination::Security, cx);
                    })),
            );
        }
        view.into_any_element()
    }

    /// Recovery copies and default protection for the Security destination.
    pub(crate) fn render_recovery_summary(&self) -> impl IntoElement {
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
        let unacknowledged = self.dashboard.acknowledged == Some(false)
            && self.dashboard.copies.is_some_and(|(present, total)| total > 0 && present == total);
        let mut summary = v_flex()
            .gap_1()
            .child(Label::new(format!("Recovery copies present: {copies}")).id("security-copies"))
            .child(
                Label::new(format!("Default protection: {encryption}")).id("security-encryption"),
            );
        if unacknowledged {
            summary = summary.child(
                div()
                    .id("security-unacknowledged")
                    .test_support()
                    .child(Alert::warning(
                        "security-unacknowledged-alert",
                        "Recovery keys are saved on the provider but not yet acknowledged on this device. Regenerate them to acknowledge a fresh set.",
                    )),
            );
        }
        summary
    }

    /// Session-only flagged files, shown on the Drive destination.
    pub(crate) fn render_flagged_summary(&self) -> impl IntoElement {
        let mut flagged = v_flex().gap_2().p_4();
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
                .id("drive-flagged-empty"),
            );
        }
        v_flex().gap_2().child(Label::new("Flagged files").id("drive-flagged-title")).child(flagged)
    }

    pub(crate) fn tile(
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
}

fn state_label(state: protocol::OperationState) -> &'static str {
    match state {
        protocol::OperationState::Pending => "Pending",
        protocol::OperationState::Running => "Running",
        protocol::OperationState::Completed => "Completed",
        protocol::OperationState::Failed => "Failed",
        protocol::OperationState::Cancelled => "Cancelled",
    }
}

fn kind_label(kind: protocol::OperationKind) -> &'static str {
    match kind {
        protocol::OperationKind::ConnectAccount => "Connect account",
        protocol::OperationKind::DisconnectAccount => "Disconnect account",
        protocol::OperationKind::RemoveAccount => "Remove account",
        protocol::OperationKind::CreateVault => "Create vault",
        protocol::OperationKind::UnlockVault => "Unlock vault",
        protocol::OperationKind::UnlockWithRecoveryKey => "Unlock with recovery key",
        protocol::OperationKind::ChangePassword => "Change password",
        protocol::OperationKind::RegenerateRecoveryKeys => "Regenerate recovery keys",
        protocol::OperationKind::ConfirmRecoveryKeysSaved => "Confirm recovery keys",
        protocol::OperationKind::AcknowledgeRecoveryKeys => "Acknowledge recovery keys",
        protocol::OperationKind::RotateVaultKey => "Rotate vault key",
        protocol::OperationKind::UploadFiles => "Upload",
        protocol::OperationKind::DownloadFile => "Download",
        protocol::OperationKind::CreateFolder => "Create folder",
        protocol::OperationKind::Rename => "Rename",
        protocol::OperationKind::Move => "Move",
        protocol::OperationKind::Delete => "Delete",
        protocol::OperationKind::SetEncryptionDefault => "Set encryption default",
        protocol::OperationKind::CancelOperation => "Cancel operation",
        protocol::OperationKind::LabelOperation => "Label operation",
    }
}

pub(crate) fn open_operation_details(
    request_id: RequestId,
    kind: &str,
    state: &str,
    progress: String,
    failure: Option<&'static str>,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) {
    let kind = kind.to_owned();
    let state = state.to_owned();
    window.open_dialog(cx, move |dialog, _, _| {
        let mut content = v_flex()
            .gap_2()
            .child(Label::new(format!("Request {request_id}")).id("operation-detail-request"))
            .child(Label::new(format!("Kind: {kind}")).id("operation-detail-kind"))
            .child(Label::new(format!("State: {state}")).id("operation-detail-state"))
            .child(Label::new(format!("Progress: {progress}")).id("operation-detail-progress"));
        if let Some(failure) = failure {
            content = content.child(Label::new(failure).id("operation-detail-failure"));
        }
        dialog.title("Operation details").child(content).footer(
            DialogFooter::new().child(
                Button::new("operation-details-close")
                    .primary()
                    .label("Close")
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            ),
        )
    });
}
