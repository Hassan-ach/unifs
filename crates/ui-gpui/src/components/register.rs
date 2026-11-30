//! Ruled registers: a vertical list with one hairline between rows.

use gpui_kit::component::label::Label;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    div, App, ElementId, Hsla, InteractiveElement as _, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, TestSupportExt as _, Window,
};

use super::Rule;
use crate::theme;

/// The semantic weight of a register row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RowTone {
    #[default]
    Neutral,
    Muted,
    Success,
    Warning,
    Danger,
    Info,
}

impl RowTone {
    pub fn color(self, cx: &App) -> Hsla {
        let palette = theme::palette(cx);
        match self {
            Self::Neutral => cx.theme().foreground,
            Self::Muted => cx.theme().muted_foreground,
            Self::Success => theme::hsla(palette.success),
            Self::Warning => theme::hsla(palette.warning),
            Self::Danger => theme::hsla(palette.danger),
            Self::Info => theme::hsla(palette.info),
        }
    }
}

/// A vertical register of application-owned rows.
#[derive(Default, IntoElement)]
pub struct Register {
    children: Vec<gpui_kit::AnyElement>,
}

impl Register {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn row(mut self, row: impl IntoElement) -> Self {
        self.children.push(row.into_any_element());
        self
    }
}

impl RenderOnce for Register {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let mut register = div().flex().flex_col().w_full().min_w_0();
        for (index, child) in self.children.into_iter().enumerate() {
            if index > 0 {
                register = register.child(Rule::hairline());
            }
            register = register.child(child);
        }
        register
    }
}

/// A stable register row: id, title, optional detail, tone and trailing action.
#[derive(IntoElement)]
pub struct RegisterRow {
    id: ElementId,
    title: SharedString,
    detail: Option<SharedString>,
    tone: RowTone,
    trailing: Option<gpui_kit::AnyElement>,
}

impl RegisterRow {
    #[track_caller]
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            id: ElementId::CodeLocation(*std::panic::Location::caller()),
            title: title.into(),
            detail: None,
            tone: RowTone::Neutral,
            trailing: None,
        }
    }

    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn tone(mut self, tone: RowTone) -> Self {
        self.tone = tone;
        self
    }

    pub fn trailing(mut self, trailing: impl IntoElement) -> Self {
        self.trailing = Some(trailing.into_any_element());
        self
    }
}

impl RenderOnce for RegisterRow {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut row = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_3()
            .w_full()
            .min_w_0()
            .py_2()
            .id(self.id.clone())
            .test_support()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .min_w_0()
                    .child(
                        Label::new(self.title)
                            .id(format!("{}-title", self.id))
                            .text_color(self.tone.color(cx)),
                    )
                    .children(self.detail.map(|detail| {
                        Label::new(detail)
                            .id(format!("{}-detail", self.id))
                            .text_color(cx.theme().muted_foreground)
                    })),
            );
        if let Some(trailing) = self.trailing {
            row = row.child(trailing);
        }
        row
    }
}
