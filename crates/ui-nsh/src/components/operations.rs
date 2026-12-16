use nsh_core::prelude::*;
use protocol::{OperationSummaryDetailed, Progress, Query, QueryResult};

use crate::services::protocol_ui::{operation_kind_label, operation_state_label, run_query};
use crate::state::AppState;
use crate::ui::error_banner;

pub struct OperationsProps {
    pub state: AppState,
}

pub fn operations(props: OperationsProps) -> impl IntoElement {
    let state = props.state.clone();
    let operations = signal(None::<Vec<OperationSummaryDetailed>>);
    let load_error = signal(None::<String>);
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

    view()
        .flex_1()
        .flex_col()
        .gap_3()
        .p_4()
        .child(text("Operations").text_lg().font_weight(FontWeight::SEMIBOLD))
        .child(
            view()
                .flex_1()
                .flex_col()
                .gap_2()
                .when_some(operations.get(), |this, list| {
                    if list.is_empty() {
                        this.child(
                            text("No active operations")
                                .text_sm()
                                .text_color(move || nsh_base::theme().muted_foreground),
                        )
                    } else {
                        let mut section = this;
                        for op in list {
                            section = section.child(operation_row(op));
                        }
                        section
                    }
                })
                .when_some(load_error.get(), |this, message| this.child(error_banner(message)))
                .child(when(
                    move || loading.get() && operations.get().is_none(),
                    || {
                        text("Loading operations…")
                            .text_sm()
                            .text_color(move || nsh_base::theme().muted_foreground)
                    },
                )),
        )
}

fn operation_row(summary: OperationSummaryDetailed) -> impl IntoElement {
    let label = summary
        .label
        .clone()
        .unwrap_or_else(|| format!("{:?}", summary.request_id));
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