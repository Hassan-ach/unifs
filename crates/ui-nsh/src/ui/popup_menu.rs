use std::rc::Rc;

use nsh_core::element::desktop::{MenuItem, popup_menu, popup_menu_at};
use nsh_core::prelude::*;

pub fn show_popup_menu(items: Vec<MenuItem>) {
    let _ = popup_menu(items);
}

pub fn show_popup_menu_at(items: Vec<MenuItem>, at: Point<Points>) {
    let _ = popup_menu_at(items, at);
}

pub fn overflow_trigger(
    label: &'static str,
    build_items: Rc<dyn Fn() -> Vec<MenuItem>>,
) -> impl IntoElement {
    crate::ui::button(
        crate::ui::ButtonVariant::Secondary,
        crate::ui::ButtonSize::Small,
        || false,
        move || show_popup_menu(build_items()),
        text(label).text_sm().font_weight(FontWeight::SEMIBOLD),
    )
}

pub fn context_menu_layer(
    build_items: Rc<dyn Fn() -> Vec<MenuItem>>,
    child: impl IntoElement,
) -> impl IntoElement {
    view()
        .on_context_menu(move |event: &ContextMenuEvent| {
            show_popup_menu_at(build_items(), event.page_position);
        })
        .child(child)
}