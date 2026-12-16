use nsh_base::theme;
use nsh_core::prelude::*;

use crate::state::{AppState, ConnectionStatus};

pub fn connection_status(state: &AppState) -> impl IntoElement {
    let status = state.connection_status();

    let color = move || match status.get() {
        ConnectionStatus::Connected => theme().primary,
        ConnectionStatus::Connecting => theme().secondary,
        ConnectionStatus::Disconnected | ConnectionStatus::Failed(_) => theme().destructive,
    };

    let status_line = state.status_line();
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(view().w(px(10.0)).h(px(10.0)).rounded_full().bg(color))
        .child(text(move || status.get().label()).text_sm().text_color(move || theme().foreground))
        .when_some(status_line.get(), |this, line| {
            this.child(
                text(line)
                    .text_xs()
                    .text_color(move || theme().muted_foreground),
            )
        })
}
