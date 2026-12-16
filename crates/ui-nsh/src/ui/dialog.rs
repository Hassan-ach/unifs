use nsh_base::dialog;

use crate::ui::theme;
use nsh_core::prelude::*;

use crate::ui::motion;

pub fn overlay_dialog(
    title: &'static str,
    description: &'static str,
    on_cancel: impl Fn() + 'static,
    body: impl IntoElement,
) -> impl IntoElement {
    dialog()
        .label(title)
        .accessibility_description(description)
        .on_cancel(move |_: &()| on_cancel())
        .flex_1()
        .items_center()
        .justify_center()
        .bg(move || theme().background.opacity(0.55))
        .child(
            view()
                .w(px(420.0))
                .max_w(px(520.0))
                .flex_col()
                .gap_4()
                .p_6()
                .rounded(move || theme().radius)
                .bg(move || theme().card)
                .border_1()
                .border_color(move || theme().border)
                .shadow_lg()
                .transition_opacity()
                .duration(motion::FAST_MS)
                .ease_out()
                .child(
                    text(title)
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(text(description).text_sm().text_color(move || theme().muted_foreground))
                .child(body),
        )
}
