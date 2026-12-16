use nsh_base::{tab, tabs, TabsElement};

use crate::ui::theme;
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use crate::ui::motion;

pub fn tab_item<T: Copy + PartialEq + 'static>(
    selected: Signal<T>,
    value: T,
    label: &'static str,
) -> impl IntoElement {
    tab()
        .selected(move || selected.get() == value)
        .on_press(move |_: &()| selected.set(value))
        .px(px(12.0))
        .py(px(8.0))
        .rounded(move || theme().radius)
        .transition_colors()
        .duration(motion::INSTANT_MS)
        .ease_out()
        .hover(|s| s.bg(move || theme().accent.opacity(0.5)))
        .child(text(label).text_sm().text_color(move || {
            if selected.get() == value {
                theme().foreground
            } else {
                theme().muted_foreground
            }
        }))
}

pub fn tab_bar(accessibility_label: &'static str) -> TabsElement {
    tabs()
        .orientation(Axis::Horizontal)
        .accessibility_label(accessibility_label)
        .flex_row()
        .self_start()
        .gap_1()
        .p_1()
        .rounded(move || theme().radius)
        .bg(move || theme().muted)
        .indicator_style(|s| {
            s.top(px(4.0))
                .bottom(px(4.0))
                .rounded(move || theme().radius)
                .bg(move || theme().background)
        })
}
