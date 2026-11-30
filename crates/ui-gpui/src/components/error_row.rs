//! One stable error shape: code, exact kind, message, and one next action.

use gpui_kit::component::label::Label;
use gpui_kit::{
    div, App, ElementId, InteractiveElement as _, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, TestSupportExt as _, Window,
};
use types::ErrorKind;

/// The exact stable name of an error kind.
#[must_use]
pub fn kind_label(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::Transient => "Transient",
        ErrorKind::RateLimited => "RateLimited",
        ErrorKind::AuthExpired => "AuthExpired",
        ErrorKind::QuotaExceeded => "QuotaExceeded",
        ErrorKind::NotFound => "NotFound",
        ErrorKind::Integrity => "Integrity",
        ErrorKind::Conflict => "Conflict",
        ErrorKind::UserActionRequired => "UserActionRequired",
        ErrorKind::Bug => "Bug",
    }
}

/// A code, exact kind, message and at most one next action.
#[derive(IntoElement)]
pub struct ErrorRow {
    id: ElementId,
    code: SharedString,
    kind: ErrorKind,
    message: SharedString,
    action: Option<gpui_kit::AnyElement>,
}

impl ErrorRow {
    #[track_caller]
    pub fn new(
        code: impl Into<SharedString>,
        kind: ErrorKind,
        message: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: ElementId::CodeLocation(*std::panic::Location::caller()),
            code: code.into(),
            kind,
            message: message.into(),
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

impl RenderOnce for ErrorRow {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let mut view = div()
            .flex()
            .flex_col()
            .gap_1()
            .id(self.id.clone())
            .test_support()
            .child(Label::new(self.message).id(format!("{}-message", self.id)))
            .child(Label::new(format!("Code: {}", self.code)).id(format!("{}-code", self.id)))
            .child(
                Label::new(format!("Kind: {}", kind_label(self.kind)))
                    .id(format!("{}-kind", self.id)),
            );
        if let Some(action) = self.action {
            view = view.child(action);
        }
        view
    }
}
