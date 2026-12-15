use nsh_core::prelude::*;
use nsh_base::theme;

use crate::state::{AppState, ConnectionStatus};

pub fn connection_status(state: &AppState) -> impl IntoElement {
    let status = state.connection_status();
    let error = state.error();

    let status_color = move || match status.get() {
        ConnectionStatus::Connected => theme().primary,
        ConnectionStatus::Connecting => theme().secondary,
        _ => theme().destructive,
    };

    view()
        .flex_row()
        .items_center()
        .gap_2()
        .p_3()
        .bg(move || theme().muted)
        .rounded(move || theme().radius)
        .child(
            view()
                .w(px(10.0))
                .h(px(10.0))
                .rounded_full()
                .bg(status_color),
        )
        .child(text(move || status.get().label()).text_sm().text_color(move || theme().foreground))
        .when_some(error.get(), move |this, message| {
            this.child(
                view()
                    .flex_auto()
                    .text_sm()
                    .text_color(move || theme().destructive)
                    .child(text(message)),
            )
        })
}
