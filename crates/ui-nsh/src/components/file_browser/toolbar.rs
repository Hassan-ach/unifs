use std::rc::Rc;

use nsh_core::prelude::*;

use crate::ui::theme;
use crate::ui::{button as ui_button, input, ButtonSize, ButtonVariant};

use super::signals::BrowserSignals;

pub fn toolbar(
    browser: BrowserSignals,
    on_new_folder: impl Fn() + 'static,
    on_upload: impl Fn() + 'static,
    complete_move: Rc<dyn Fn()>,
) -> impl IntoElement {
    let moving_item = browser.moving_item;
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .p_4()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(move || theme().border)
        .child(view().flex_1().min_w(px(160.0)).child(input(input::InputProps {
            placeholder: "Search files and folders".to_owned(),
            value: browser.search_text,
            masked: false,
        })))
        .child(ui_button(
            ButtonVariant::Primary,
            ButtonSize::Medium,
            || false,
            on_upload,
            text("Upload"),
        ))
        .child(ui_button(
            ButtonVariant::Secondary,
            ButtonSize::Medium,
            || false,
            on_new_folder,
            text("New folder"),
        ))
        .child(when(
            move || moving_item.get().is_some(),
            move || {
                ui_button(
                    ButtonVariant::Primary,
                    ButtonSize::Medium,
                    || false,
                    {
                        let complete_move = complete_move.clone();
                        move || complete_move()
                    },
                    text("Move here"),
                )
            },
        ))
}
