use nsh_base::theme;
use nsh_core::prelude::*;

use crate::services::protocol_ui::StructuredError;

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

pub fn structured_error_banner(error: StructuredError) -> impl IntoElement {
    view()
        .flex_col()
        .gap_1()
        .p_3()
        .rounded(move || theme().radius)
        .bg(move || theme().destructive.opacity(0.1))
        .border_1()
        .border_color(move || theme().destructive.opacity(0.5))
        .child(
            text(error.hint)
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().destructive),
        )
        .child(
            text(error.code.clone())
                .text_xs()
                .text_color(move || theme().destructive.opacity(0.85)),
        )
}