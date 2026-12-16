//! `Button`: a styled button built on `nsh/base`'s `button`.
//! Takes `variant`, `size`, `disabled` and `on_press` — never raw colors or radii.

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

/// Visual variant of a button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    /// Primary action: filled, prominent.
    #[default]
    Primary,
    /// Secondary action: outlined/subtle fill.
    Secondary,
    /// Destructive action: red-toned.
    Destructive,
}

/// Size of a button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonSize {
    Small,
    /// Default size.
    #[default]
    Medium,
    Large,
}

/// A styled button built on `nsh/base`'s `button`.
///
/// Consumers choose `variant` and `size`; colors and radii come from the theme.
pub fn button(
    variant: ButtonVariant,
    size: ButtonSize,
    disabled: bool,
    on_press: impl Fn() + 'static,
    child: impl IntoElement,
) -> impl IntoElement {
    let bg = match variant {
        ButtonVariant::Primary => move || theme().primary,
        ButtonVariant::Secondary => move || theme().secondary,
        ButtonVariant::Destructive => move || theme().destructive,
    };
    let fg = match variant {
        ButtonVariant::Primary => move || theme().primary_foreground,
        ButtonVariant::Secondary => move || theme().secondary_foreground,
        ButtonVariant::Destructive => move || theme().foreground,
    };

    let (px_h, px_v) = match size {
        ButtonSize::Small => (px(12.0), px(8.0)),
        ButtonSize::Medium => (px(16.0), px(10.0)),
        ButtonSize::Large => (px(20.0), px(12.0)),
    };

    base_button()
        .disabled(disabled)
        .bg(bg)
        .text_color(fg)
        .rounded(move || theme().radius)
        .px(px_h)
        .py(px_v)
        .active(|s| s.bg(move || theme().primary.opacity(0.9)))
        .on_press(on_press)
        .child(child)
}
