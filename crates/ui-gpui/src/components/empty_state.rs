//! One explanation and one valid action for an empty surface.

use gpui_kit::component::empty::{Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyTitle};
use gpui_kit::{
    div, App, ElementId, InteractiveElement as _, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, TestSupportExt as _, Window,
};

/// A centered empty state with a title, a description and at most one action.
#[derive(IntoElement)]
pub struct EmptyState {
    id: ElementId,
    title: SharedString,
    description: SharedString,
    action: Option<gpui_kit::AnyElement>,
}

impl EmptyState {
    #[track_caller]
    pub fn new(title: impl Into<SharedString>, description: impl Into<SharedString>) -> Self {
        Self {
            id: ElementId::CodeLocation(*std::panic::Location::caller()),
            title: title.into(),
            description: description.into(),
            action: None,
        }
    }

    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let header = EmptyHeader::new()
            .title(EmptyTitle::new().child(self.title))
            .description(EmptyDescription::new().child(self.description));
        let content = EmptyContent::new().children(self.action);
        div()
            .w_full()
            .min_w_0()
            .id(self.id.clone())
            .test_support()
            .child(Empty::new().header(header).content(content))
    }
}
