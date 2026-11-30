//! Status text is a Tag; a Badge is reserved for counts and dots.

use gpui_kit::component::label::Label;
use gpui_kit::component::tag::Tag;
use gpui_kit::{
    div, App, ElementId, InteractiveElement as _, IntoElement, ParentElement, RenderOnce,
    SharedString, Window,
};

use super::RowTone;

/// A textual status chip with one semantic tone.
#[derive(IntoElement)]
pub struct StatusTag {
    id: ElementId,
    text: SharedString,
    tone: RowTone,
}

impl StatusTag {
    #[track_caller]
    pub fn new(text: impl Into<SharedString>, tone: RowTone) -> Self {
        Self {
            id: ElementId::CodeLocation(*std::panic::Location::caller()),
            text: text.into(),
            tone,
        }
    }

    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }
}

impl RenderOnce for StatusTag {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let tag = match self.tone {
            RowTone::Success => Tag::success(),
            RowTone::Warning => Tag::warning(),
            RowTone::Danger => Tag::danger(),
            RowTone::Info => Tag::info(),
            RowTone::Neutral | RowTone::Muted => Tag::secondary(),
        };
        div()
            .id(self.id.clone())
            .child(tag.child(Label::new(self.text).id(format!("{}-text", self.id))))
    }
}
