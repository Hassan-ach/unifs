//! Section headers and the single owner of horizontal rules.

use gpui_kit::component::label::Label;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    div, px, App, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement,
    RenderOnce, SharedString, Styled, TestSupportExt as _, Window,
};

use super::DisplayText;
use crate::theme;

/// A Syne title, an optional muted description, and an owned hairline.
#[derive(IntoElement)]
pub struct SectionHeader {
    id: ElementId,
    title: SharedString,
    description: Option<SharedString>,
}

impl SectionHeader {
    #[track_caller]
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            id: ElementId::CodeLocation(*std::panic::Location::caller()),
            title: title.into(),
            description: None,
        }
    }

    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }
}

impl RenderOnce for SectionHeader {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut header = div()
            .flex()
            .flex_col()
            .gap_2()
            .w_full()
            .min_w_0()
            .id(self.id.clone())
            .child(DisplayText::new(self.title).id(format!("{}-title", self.id)));
        if let Some(description) = self.description {
            header = header.child(
                Label::new(description)
                    .id(format!("{}-description", self.id))
                    .text_color(cx.theme().muted_foreground),
            );
        }
        header.child(Rule::hairline().id(format!("{}-rule", self.id)))
    }
}

/// A horizontal rule at hairline or strong weight.
#[derive(IntoElement)]
pub struct Rule {
    id: ElementId,
    strong: bool,
}

impl Rule {
    #[track_caller]
    pub fn hairline() -> Self {
        Self { id: ElementId::CodeLocation(*std::panic::Location::caller()), strong: false }
    }

    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    pub fn strong(mut self) -> Self {
        self.strong = true;
        self
    }
}

impl RenderOnce for Rule {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        div().h(px(1.)).w_full().bg(theme::rule_color(cx, self.strong)).id(self.id).test_support()
    }
}

/// Keep the unused `Context` import honest for callers that wrap sections in
/// entities; this is a compile-time module marker only.
#[allow(dead_code)]
fn _context_marker(_: &mut Context<()>) {}
