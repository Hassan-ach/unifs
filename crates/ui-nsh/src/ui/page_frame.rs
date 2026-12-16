use nsh_base::theme;
use nsh_core::prelude::*;

pub fn centered_stage(
    title: impl Into<String>,
    subtitle: impl Into<String>,
    body: impl IntoElement,
) -> impl IntoElement {
    let title = title.into();
    let subtitle = subtitle.into();
    view()
        .flex_1()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_6()
        .p_8()
        .bg(move || theme().background)
        .child(
            view()
                .flex_col()
                .gap_2()
                .items_center()
                .child(
                    text(title)
                        .text_xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(
                    text(subtitle)
                        .text_sm()
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(body)
}

pub fn workspace_page(
    title: &'static str,
    subtitle: &'static str,
    body: impl IntoElement,
) -> impl IntoElement {
    scroll()
        .flex_1()
        .child(
            view()
                .flex_col()
                .gap_4()
                .p_4()
                .child(text(title).text_lg().font_weight(FontWeight::SEMIBOLD))
                .child(
                    text(subtitle)
                        .text_sm()
                        .text_color(move || theme().muted_foreground),
                )
                .child(body),
        )
}