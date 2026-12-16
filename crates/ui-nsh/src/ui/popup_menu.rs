use std::rc::Rc;

use nsh_core::element::desktop::{popup_menu, popup_menu_at, MenuItem};
use nsh_core::prelude::*;

pub fn show_popup_menu(items: Vec<MenuItem>) {
    drop(popup_menu(items));
}

pub fn show_popup_menu_at(items: Vec<MenuItem>, at: Point<Points>) {
    drop(popup_menu_at(items, at));
}

pub fn overflow_trigger(build_items: Rc<dyn Fn() -> Vec<MenuItem>>) -> impl IntoElement {
    crate::ui::icon_button(
        crate::ui::ButtonVariant::Secondary,
        "More",
        || false,
        move || show_popup_menu(build_items()),
        crate::ui::icon_ellipsis(),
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
