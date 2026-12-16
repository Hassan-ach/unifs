use nsh_base::theme;
use nsh_core::prelude::*;

pub fn section(title: &'static str, description: &'static str, body: impl IntoElement) -> impl IntoElement {
    view()
        .flex_col()
        .gap_2()
        .child(
            text(title)
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
        .child(
            text(description)
                .text_xs()
                .text_color(move || theme().muted_foreground),
        )
        .child(body)
}