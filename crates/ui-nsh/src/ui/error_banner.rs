use crate::ui::theme;
use nsh_core::prelude::*;

pub fn error_banner(message: impl Into<String>) -> impl IntoElement {
    let message = message.into();
    view()
        .p_3()
        .rounded(move || theme().radius)
        .bg(move || theme().destructive.opacity(0.1))
        .border_1()
        .border_color(move || theme().destructive.opacity(0.5))
        .child(text(message).text_sm().text_color(move || theme().destructive))
}
