use std::rc::Rc;

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::ui::{button as ui_button, ButtonSize, ButtonVariant};

pub struct BreadcrumbSegment {
    pub label: String,
}

pub fn folder_breadcrumb(
    segments: Vec<BreadcrumbSegment>,
    on_navigate: Rc<dyn Fn(usize)>,
) -> impl IntoElement {
    if segments.len() <= 1 {
        return view();
    }
    let last = segments.len() - 1;
    let mut row = view().flex_row().flex_wrap().items_center().gap_1();
    for (index, segment) in segments.into_iter().enumerate() {
        if index > 0 {
            row = row.child(
                text("›")
                    .text_sm()
                    .text_color(move || theme().muted_foreground),
            );
        }
        if index == last {
            row = row.child(
                text(segment.label)
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().foreground),
            );
        } else {
            let on_navigate = on_navigate.clone();
            let label = segment.label;
            row = row.child(ui_button(
                ButtonVariant::Secondary,
                ButtonSize::Small,
                false,
                move || on_navigate(index),
                text(label).text_sm(),
            ));
        }
    }
    row
}