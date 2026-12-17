use std::rc::Rc;

use crate::ui::theme;
use nsh_core::prelude::*;
use protocol::{Command, OperationState, OperationSummaryDetailed, Progress, Query, QueryResult};
use types::RequestId;

use crate::services::daemon_command::run_command;
use crate::services::protocol_ui::{
    global_event_summary, operation_kind_label, operation_state_label, run_query,
};
use crate::state::AppState;
use crate::ui::{
    button as ui_button, error_notice, section, workspace_page, ButtonSize, ButtonVariant,
};

pub struct OperationsProps {
    pub state: AppState,
}

pub fn operations(props: OperationsProps) -> impl IntoElement {
    let state = props.state.clone();
    let operations = signal(Vec::<OperationSummaryDetailed>::new());
    let load_error = signal(None::<String>);
    let action_error = signal(None::<String>);
    let loaded = signal(false);

    let state_loader = state.clone();
    effect(move || {
        let connected = state_loader.connection_status().get().is_connected();
        let epoch = state_loader.operations_epoch().get();
        if !connected {
            operations.set(Vec::new());
            loaded.set(false);
            return;
        }
        let _ = epoch;
        let client = state_loader.daemon_client();
        spawn(async move {
            match run_query(&client, Query::ListOperationsDetailed, |result| match result {
                QueryResult::OperationsDetailed(list) => Ok(list.operations),
                _ => Err("unexpected operations reply".to_owned()),
            })
            .await
            {
                Ok(list) => {
                    operations.set(list);
                    load_error.set(None);
                }
                Err(message) => load_error.set(Some(message)),
            }
            loaded.set(true);
        });
    });

    let cancel_operation: Rc<dyn Fn(RequestId)> = {
        let state = state.clone();
        Rc::new(move |target: RequestId| {
            let client = state.daemon_client();
            let state = state.clone();
            action_error.set(None);
            spawn(async move {
                match run_command(&client, Command::CancelOperation { target_request_id: target })
                    .await
                {
                    Ok(()) => state.bump_operations(),
                    Err(message) => action_error.set(Some(message)),
                }
            });
        })
    };

    let events = state.events();

    workspace_page(
        "Operations",
        "Uploads, sync, and other vault tasks.",
        view()
            .flex_col()
            .gap_4()
            .child(error_notice(load_error))
            .child(error_notice(action_error))
            .child(when(
                move || !loaded.get(),
                || {
                    text("Loading operations…")
                        .text_sm()
                        .text_color(move || theme().muted_foreground)
                },
            ))
            .child(section(
                "In progress",
                "Tasks you can cancel while they run.",
                view()
                    .flex_col()
                    .gap_2()
                    .child(when(
                        move || {
                            loaded.get()
                                && operations.get().iter().all(|op| {
                                    !matches!(
                                        op.state,
                                        OperationState::Pending | OperationState::Running
                                    )
                                })
                        },
                        || {
                            text("Nothing is running right now.")
                                .text_sm()
                                .text_color(move || theme().muted_foreground)
                        },
                    ))
                    .child(each(
                        move || {
                            operations
                                .get()
                                .into_iter()
                                .filter(|op| {
                                    matches!(
                                        op.state,
                                        OperationState::Pending | OperationState::Running
                                    )
                                })
                                .collect::<Vec<_>>()
                        },
                        |op| op.request_id,
                        {
                            let cancel_operation = cancel_operation.clone();
                            move |op, _index| active_row(op.get(), cancel_operation.clone())
                        },
                    )),
            ))
            .child(section(
                "History",
                "Recent commands tracked by the daemon.",
                view()
                    .flex_col()
                    .gap_2()
                    .child(when(
                        move || loaded.get() && operations.get().is_empty(),
                        || {
                            text("No recorded operations yet.")
                                .text_sm()
                                .text_color(move || theme().muted_foreground)
                        },
                    ))
                    .child(each(
                        move || {
                            let mut recent = operations.get();
                            recent.reverse();
                            recent.truncate(20);
                            recent
                        },
                        |op| op.request_id,
                        move |op, _index| operation_row(op.get()),
                    )),
            ))
            .child(section(
                "Live activity",
                "Events from the daemon while this window is open.",
                view()
                    .flex_col()
                    .gap_1()
                    .child(when(
                        move || events.get().is_empty(),
                        || {
                            text("Activity will show here after sync, uploads, or account changes.")
                                .text_sm()
                                .text_color(move || theme().muted_foreground)
                        },
                    ))
                    .child(each(
                        move || {
                            events
                                .get()
                                .into_iter()
                                .rev()
                                .take(15)
                                .enumerate()
                                .map(|(index, event)| (index, global_event_summary(&event)))
                                .collect::<Vec<_>>()
                        },
                        |(index, _)| *index,
                        move |line, _index| {
                            text(line.get().1)
                                .text_xs()
                                .text_color(move || theme().muted_foreground)
                        },
                    )),
            )),
    )
}

fn active_row(
    summary: OperationSummaryDetailed,
    cancel: Rc<dyn Fn(RequestId)>,
) -> impl IntoElement {
    let request_id = summary.request_id;
    view().flex_col().gap_2().child(operation_row(summary)).child(ui_button(
        ButtonVariant::Secondary,
        ButtonSize::Small,
        || false,
        move || cancel(request_id),
        text("Cancel"),
    ))
}

fn operation_row(summary: OperationSummaryDetailed) -> impl IntoElement {
    let label = summary.label.clone().unwrap_or_else(|| format!("{}", summary.request_id));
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
        .rounded(move || theme().radius)
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .child(
            text(title)
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
        .child(text(label).text_xs().text_color(move || theme().muted_foreground))
        .child(text(progress).text_xs().text_color(move || theme().muted_foreground))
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
        let line =
            format_progress(Progress { completed: 3, total: Some(10), unit: ProgressUnit::Items });
        assert!(line.contains("3 / 10"));
    }

    #[test]
    fn operation_labels_are_human_readable() {
        assert_eq!(operation_kind_label(OperationKind::UploadFiles), "Upload");
        assert_eq!(operation_state_label(OperationState::Running), "Running");
    }
}
