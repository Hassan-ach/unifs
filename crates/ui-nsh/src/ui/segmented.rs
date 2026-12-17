use nsh_base::{toggle, toggle_group, ToggleGroupElement};

use crate::ui::theme;
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use crate::ui::motion;

pub fn segmented_group() -> ToggleGroupElement {
    toggle_group()
        .axis(Axis::Horizontal)
        .flex_row()
        .self_start()
        .gap_1()
        .p_1()
        .rounded(move || theme().radius)
        .bg(move || theme().muted)
}

pub fn segmented_option<T: Copy + PartialEq + 'static>(
    selected: Signal<T>,
    value: T,
    label: &'static str,
    disabled: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    toggle()
        .pressed(move || selected.get() == value)
        .disabled(disabled)
        .accessibility_label(label)
        .on_change(move |_: &bool| on_press())
        .px(px(12.0))
        .py(px(8.0))
        .rounded(move || theme().radius)
        .transition_colors()
        .duration(motion::INSTANT_MS)
        .ease_out()
        .bg(move || if selected.get() == value { theme().background } else { theme().muted })
        .hover(|s| s.opacity(0.92))
        .active(|s| s.scale(motion::PRESS_SCALE).opacity(0.85))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .child(text(label).text_sm().text_color(move || {
            if selected.get() == value {
                theme().foreground
            } else {
                theme().muted_foreground
            }
        }))
}
