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
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::AppContext as _;

    #[test]
    fn a_known_code_uses_the_specific_message_and_names_the_code() {
        let detail = detail_for("app.runtime.start", ErrorKind::Bug);
        assert!(detail.contains("The core could not start."), "{detail}");
        assert!(detail.contains("Error code: app.runtime.start"), "{detail}");
    }

    #[test]
    fn an_unknown_code_falls_back_to_the_kind_message() {
        let detail = detail_for("future.startup.code", ErrorKind::Integrity);
        assert!(detail.contains("could not be verified"), "{detail}");
        assert!(detail.contains("future.startup.code"), "{detail}");
    }

    #[test]
    fn detail_text_does_not_include_file_paths() {
        let detail = detail_for(WINDOW_CODE, ErrorKind::Bug);
        assert!(!detail.contains('/'), "{detail}");
        assert!(!detail.contains('\\'), "{detail}");
    }

    #[gpui_kit::test]
    fn the_fatal_surface_shows_the_message_code_and_exit(cx: &mut gpui_kit::TestAppContext) {
        cx.update(gpui_kit::init);
        let detail = detail_for(WINDOW_CODE, ErrorKind::Bug);
        let handle = cx
            .update(|cx| {
                gpui_kit::open_window(gpui_kit::WindowOptions::default(), cx, move |_, cx| {
                    cx.new(|_| FatalSurface::new(detail))
                })
            })
            .map(|(handle, _)| handle)
            .expect("open fatal window");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("fatal-title").is_some());
            assert!(window.try_find("startup-failure").is_some());
            assert!(window.try_find("startup-exit").is_some());
        })
        .expect("window");
    }
}
