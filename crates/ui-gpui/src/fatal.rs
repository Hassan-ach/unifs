//! The shared fatal startup surface.
//!
//! Every startup failure the UI can render ends here: one sentence the user
//! can act on, the stable error code, and a Close button. Diagnostics keep
//! paths and provider text out of the window.

use gpui_kit::component::button::Button;
use gpui_kit::component::{label::Label, v_flex};
use gpui_kit::{Context, IntoElement, ParentElement, Render, Styled, Window};
use types::ErrorKind;

use crate::catalog;

/// Stable code used when the main window cannot be created.
pub const WINDOW_CODE: &str = "ui.window.open";

/// The visible text for a startup failure: the catalog message and the code.
#[must_use]
pub fn detail_for(code: &str, kind: ErrorKind) -> String {
    format!("{}\nError code: {code}", catalog::message_for_parts(code, kind))
}

/// A window-sized fatal notice with a single exit action.
pub struct FatalSurface {
    detail: String,
}

impl FatalSurface {
    #[must_use]
    pub fn new(detail: impl Into<String>) -> Self {
        Self { detail: detail.into() }
    }
}

impl Render for FatalSurface {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .p_8()
            .gap_4()
            .child(Label::new("Unifs cannot start").id("fatal-title"))
            .child(Label::new(self.detail.clone()).id("startup-failure"))
            .child(Button::new("startup-exit").label("Close").on_click(|_, _, cx| cx.quit()))
    }
}

#[cfg(test)]
mod tests;
