use nsh_base::button as base_button;

use crate::ui::theme;
use nsh_core::prelude::*;

use crate::ui::motion;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    #[default]
    Primary,
    Secondary,
    Destructive,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonSize {
    Small,
    #[default]
    Medium,
}

pub fn button(
    variant: ButtonVariant,
    size: ButtonSize,
    disabled: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
    child: impl IntoElement,
) -> impl IntoElement {
    let (px_h, px_v) = match size {
        ButtonSize::Small => (px(12.0), px(8.0)),
        ButtonSize::Medium => (px(16.0), px(10.0)),
    };

    base_button()
        .disabled(disabled)
        .bg(move || match variant {
            ButtonVariant::Primary => theme().primary,
            ButtonVariant::Secondary => theme().secondary,
            ButtonVariant::Destructive => theme().destructive,
        })
        .text_color(move || match variant {
            ButtonVariant::Primary => theme().primary_foreground,
            ButtonVariant::Secondary => theme().secondary_foreground,
            ButtonVariant::Destructive => theme().primary_foreground,
        })
        .rounded(move || theme().radius)
        .px(px_h)
        .py(px_v)
        .transition_transform()
        .transition_colors()
        .duration(motion::FAST_MS)
        .ease_out()
        .hover(|s| s.opacity(0.92))
        .active(|s| s.scale(motion::PRESS_SCALE).opacity(0.85))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .disabled_style(|s| s.opacity(0.5))
        .on_press(on_press)
        .child(child)
}

pub fn icon_button(
    variant: ButtonVariant,
    accessibility_label: &'static str,
    disabled: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
    child: impl IntoElement,
) -> impl IntoElement {
    base_button()
        .accessibility_label(accessibility_label)
        .disabled(disabled)
        .bg(move || match variant {
            ButtonVariant::Primary => theme().primary,
            ButtonVariant::Secondary => theme().secondary,
            ButtonVariant::Destructive => theme().destructive,
        })
        .text_color(move || match variant {
            ButtonVariant::Primary => theme().primary_foreground,
            ButtonVariant::Secondary => theme().secondary_foreground,
            ButtonVariant::Destructive => theme().primary_foreground,
        })
        .rounded(move || theme().radius)
        .size(px(32.0))
        .items_center()
        .justify_center()
        .transition_transform()
        .transition_colors()
        .duration(motion::FAST_MS)
        .ease_out()
        .hover(|s| s.opacity(0.92))
        .active(|s| s.scale(motion::PRESS_SCALE).opacity(0.85))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .disabled_style(|s| s.opacity(0.5))
        .on_press(on_press)
        .child(child)
}
