mod stage;
mod workspace;

use crate::components::connection_status::connection_status;
use crate::state::{AppState, ConnectionStatus};
use crate::ui::theme;
use crate::ui::{button as ui_button, error_notice, ButtonSize, ButtonVariant};
use nsh_core::prelude::*;
use stage::main_stage;
use workspace::UnlockedTab;

pub fn app_shell(state: AppState) -> impl IntoElement {
    let status = state.connection_status();
    let user_error = state.error();
    let tab = signal(UnlockedTab::Files);

    let state_header = state.clone();
    let header = move || {
        view()
            .flex_col()
            .gap_2()
            .p_4()
            .bg(move || theme().card)
            .border_b_1()
            .border_color(move || theme().border)
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(
                        text("Unifs")
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().foreground),
                    )
                    .child(connection_status(&state_header))
                    .child(view().flex_1())
                    .child(when(move || matches!(status.get(), ConnectionStatus::Failed(_)), {
                        let state = state_header.clone();
                        move || {
                            ui_button(
                                ButtonVariant::Secondary,
                                ButtonSize::Medium,
                                || false,
                                {
                                    let state = state.clone();
                                    move || {
                                        state.clear_error();
                                        state.reconnect();
                                    }
                                },
                                text("Try again"),
                            )
                        }
                    })),
            )
            .child(error_notice(user_error))
    };

    let state_body = state.clone();
    view()
        .flex_1()
        .flex_col()
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .child(header())
        .child(main_stage(state_body, tab))
}
