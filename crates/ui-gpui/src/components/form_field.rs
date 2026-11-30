//! A labeled form field with description and validation text.

use gpui_kit::component::label::Label;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    div, App, ElementId, InteractiveElement as _, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, TestSupportExt as _, Window,
};

use crate::theme;

/// A visible label, optional description, optional validation and the control.
#[derive(IntoElement)]
pub struct FormField {
    id: ElementId,
    label: SharedString,
    description: Option<SharedString>,
    validation: Option<SharedString>,
    child: Option<gpui_kit::AnyElement>,
}

impl FormField {
    #[track_caller]
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            id: ElementId::CodeLocation(*std::panic::Location::caller()),
            label: label.into(),
            description: None,
            validation: None,
            child: None,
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

    pub fn validation(mut self, validation: impl Into<SharedString>) -> Self {
        self.validation = Some(validation.into());
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.child = Some(child.into_any_element());
        self
    }
}

impl RenderOnce for FormField {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut field = div()
            .flex()
            .flex_col()
            .gap_1()
            .w_full()
            .min_w_0()
            .id(self.id.clone())
            .test_support()
            .child(Label::new(self.label).id(format!("{}-label", self.id)));
        if let Some(description) = self.description {
            field = field.child(
                Label::new(description)
                    .id(format!("{}-description", self.id))
                    .text_color(cx.theme().muted_foreground),
            );
        }
        if let Some(child) = self.child {
            field = field.child(child);
        }
        if let Some(validation) = self.validation {
            field = field.child(
                Label::new(validation)
                    .id(format!("{}-validation", self.id))
                    .text_color(theme::danger_text(cx)),
            );
        }
        field
    }
}
