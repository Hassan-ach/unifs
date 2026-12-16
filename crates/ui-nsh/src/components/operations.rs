use std::rc::Rc;

use nsh_core::prelude::*;
use protocol::{Command, GlobalEvent, OperationState, OperationSummaryDetailed, Progress, Query, QueryResult};
use types::RequestId;

use crate::services::daemon_command::run_command;
use crate::services::protocol_ui::{
    global_event_summary, operation_kind_label, operation_state_label, run_query,
};
use crate::state::AppState;
use crate::ui::{button as ui_button, error_banner, section, ButtonSize, ButtonVariant};

pub struct OperationsProps {
    pub state: AppState,
}

pub fn operations(props: OperationsProps) -> impl IntoElement {
    let state = props.state.clone();
    let operations = signal(None::<Vec<OperationSummaryDetailed>>);
    let load_error = signal(None::<String>);
    let action_error = signal(None::<String>);
    let loading = signal(false);

    let state_loader = state.clone();
    effect(move || {
        let connected = state_loader.connection_status().get().is_connected();
        let epoch = state_loader.operations_epoch().get();
        if !connected {
            operations.set(None);
            return;
        }
        let _ = epoch;
        let client = state_loader.daemon_client();
        let operations = operations;
        let load_error = load_error;
        let loading = loading;
        loading.set(true);
        spawn(async move {
            match run_query(&client, Query::ListOperationsDetailed, |result| match result {
                QueryResult::OperationsDetailed(list) => Ok(list.operations),
                _ => Err("unexpected operations reply".to_owned()),
            })
            .await
            {
                Ok(list) => {
                    operations.set(Some(list));
                    load_error.set(None);
                }
                Err(message) => load_error.set(Some(message)),
            }
            loading.set(false);
        });
    });

    let cancel_operation: Rc<dyn Fn(RequestId)> = {
        let state = state.clone();
        let action_error = action_error;
        Rc::new(move |target: RequestId| {
            let client = state.daemon_client();
            let state = state.clone();
            action_error.set(None);
            spawn(async move {
                match run_command(
                    &client,
                    Command::CancelOperation {
                        target_request_id: target,
                    },
                )
                .await
                {
                    Ok(()) => state.bump_operations(),
                    Err(message) => action_error.set(Some(message)),
                }
            });
        })
    };

    let events = state.events();

    view()
        .flex_1()
        .flex_col()
        .gap_4()
        .p_4()
        .child(text("Operations").text_lg().font_weight(FontWeight::SEMIBOLD))
        .child(
            text("Background work from uploads, sync, and other vault tasks.")
                .text_sm()
                .text_color(move || nsh_base::theme().muted_foreground),
        )
        .when_some(load_error.get(), |this, message| this.child(error_banner(message)))
        .when_some(action_error.get(), |this, message| this.child(error_banner(message)))
        .child(when(
            move || loading.get() && operations.get().is_none(),
            || {
                text("Loading operations…")
                    .text_sm()
                    .text_color(move || nsh_base::theme().muted_foreground)
            },
        ))
        .when_some(operations.get(), |this, list| {
            let active: Vec<_> = list
                .iter()
                .filter(|op| {
                    matches!(op.state, OperationState::Pending | OperationState::Running)
                })
                .cloned()
                .collect();
            let recent: Vec<_> = list.iter().rev().take(20).cloned().collect();
            this.child(section(
                "In progress",
                if active.is_empty() {
                    "Nothing is running right now."
                } else {
                    "Tasks you can cancel while they run."
                },
                active_section(active, cancel_operation.clone()),
            ))
            .child(section(
                "History",
                "Recent commands tracked by the daemon (newest first).",
                history_section(recent),
            ))
        })
        .child(section(
            "Live activity",
            "Events from the daemon while this window is open.",
            activity_section(events),
        ))
}

fn active_section(active: Vec<OperationSummaryDetailed>, cancel: Rc<dyn Fn(RequestId)>) -> impl IntoElement {
    if active.is_empty() {
        return view().child(
            text("No active operations")
                .text_sm()
                .text_color(move || nsh_base::theme().muted_foreground),
        );
    }
    let mut column = view().flex_col().gap_2();
    for op in active {
        column = column.child(active_row(op, cancel.clone()));
    }
    column
}

fn history_section(recent: Vec<OperationSummaryDetailed>) -> impl IntoElement {
    if recent.is_empty() {
        return view().child(
            text("No recorded operations yet. Upload a file or run another vault task.")
                .text_sm()
                .text_color(move || nsh_base::theme().muted_foreground),
        );
    }
    let mut column = view().flex_col().gap_2();
    for op in recent {
        column = column.child(operation_row(op));
    }
    column
}

fn activity_section(events: Signal<Vec<GlobalEvent>>) -> impl IntoElement {
    let lines: Vec<String> = events
        .get()
        .iter()
        .rev()
        .take(15)
        .map(global_event_summary)
        .collect();
    if lines.is_empty() {
        return view().child(
            text("Activity will show here after sync, uploads, or account changes.")
                .text_sm()
                .text_color(move || nsh_base::theme().muted_foreground),
        );
    }
    let mut column = view().flex_col().gap_1();
    for line in lines {
        column = column.child(
            text(line)
                .text_xs()
                .text_color(move || nsh_base::theme().muted_foreground),
        );
    }
    column
}

fn active_row(summary: OperationSummaryDetailed, cancel: Rc<dyn Fn(RequestId)>) -> impl IntoElement {
    let request_id = summary.request_id;
    view()
        .flex_col()
        .gap_2()
        .child(operation_row(summary))
        .child(ui_button(
            ButtonVariant::Secondary,
            ButtonSize::Small,
            false,
            move || cancel(request_id),
            text("Cancel"),
        ))
}

fn operation_row(summary: OperationSummaryDetailed) -> impl IntoElement {
    let label = summary
        .label
        .clone()
        .unwrap_or_else(|| format!("{}", summary.request_id));
    let title = format!(
        "{} — {}",
        operation_kind_label(summary.kind),
        operation_state_label(summary.state)
    );
    let progress = format_progress(summary.progress);

    view()
        .flex_col()
        .gap_1()
        .p_3()
        .rounded(move || nsh_base::theme().radius)
        .bg(move || nsh_base::theme().card)
        .border_1()
        .border_color(move || nsh_base::theme().border)
        .child(
            text(title)
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || nsh_base::theme().foreground),
        )
        .child(
            text(label)
                .text_xs()
                .text_color(move || nsh_base::theme().muted_foreground),
        )
        .child(
            text(progress)
                .text_xs()
                .text_color(move || nsh_base::theme().muted_foreground),
        )
}

fn format_progress(progress: Progress) -> String {
    let Progress { completed, total, unit } = progress;
    match total {
        Some(total) => format!("{completed} / {total} ({unit:?})"),
        None => format!("{completed} ({unit:?})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{OperationKind, OperationState, ProgressUnit};

    #[test]
    fn format_progress_with_total() {
        let line = format_progress(Progress {
            completed: 3,
            total: Some(10),
            unit: ProgressUnit::Items,
        });
        assert!(line.contains("3 / 10"));
    }

    #[test]
    fn operation_labels_are_human_readable() {
        assert_eq!(operation_kind_label(OperationKind::UploadFiles), "Upload");
        assert_eq!(operation_state_label(OperationState::Running), "Running");
    }
}