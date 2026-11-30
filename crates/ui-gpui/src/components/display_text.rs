//! The Syne display role, which the kit theme has no field for.

use gpui_kit::component::label::Label;
use gpui_kit::{px, App, ElementId, IntoElement, RenderOnce, SharedString, Styled, Window};

/// A display title in the product display family.
#[derive(IntoElement)]
pub struct DisplayText {
    id: ElementId,
    text: SharedString,
}

impl DisplayText {
    #[track_caller]
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { id: ElementId::CodeLocation(*std::panic::Location::caller()), text: text.into() }
    }

    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }
}

impl RenderOnce for DisplayText {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        Label::new(self.text)
            .id(self.id)
            .font_family(crate::fonts::SYNE)
            .text_size(px(30.))
            .line_height(px(36.))
    }
}
