use std::rc::Rc;

use nsh_base::dialog;

use crate::ui::theme;
use nsh_core::prelude::*;

use crate::ui::button as ui_button;
use crate::ui::input::{input_submit, InputProps};
use crate::ui::motion;
use crate::ui::{ButtonSize, ButtonVariant};

pub fn overlay_dialog(
    title: impl Into<String>,
    description: impl Into<String>,
    on_cancel: impl Fn() + 'static,
    body: impl IntoElement,
) -> impl IntoElement {
    let title = title.into();
    let description = description.into();
    let title_text = title.clone();
    let description_text = description.clone();
    dialog()
        .label(title)
        .accessibility_description(description)
        .on_cancel(move |_: &()| on_cancel())
        .flex_1()
        .items_center()
        .justify_center()
        .bg(move || theme().background.opacity(0.55))
        .child(
            view()
                .w(px(420.0))
                .max_w(px(520.0))
                .flex_col()
                .gap_4()
                .p_6()
                .rounded(move || theme().radius)
                .bg(move || theme().card)
                .border_1()
                .border_color(move || theme().border)
                .shadow_lg()
                .transition_opacity()
                .duration(motion::FAST_MS)
                .ease_out()
                .child(
                    text(title_text)
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(
                    text(description_text).text_sm().text_color(move || theme().muted_foreground),
                )
                .child(body),
        )
}

pub struct PromptDialogProps {
    pub title: String,
    pub description: String,
    pub placeholder: String,
    pub value: Signal<String>,
    pub confirm_label: String,
    pub on_confirm: Rc<dyn Fn()>,
    pub on_cancel: Rc<dyn Fn()>,
}

pub fn prompt_dialog(props: PromptDialogProps) -> impl IntoElement {
    let on_confirm = props.on_confirm;
    let on_cancel = props.on_cancel;
    let value = props.value;
    overlay_dialog(
        props.title,
        props.description,
        {
            let on_cancel = on_cancel.clone();
            move || on_cancel()
        },
        view()
            .flex_col()
            .gap_3()
            .child(input_submit(
                InputProps { placeholder: props.placeholder, value, masked: false },
                {
                    let on_confirm = on_confirm.clone();
                    move || {
                        if !value.get().trim().is_empty() {
                            on_confirm();
                        }
                    }
                },
            ))
            .child(dialog_actions(
                props.confirm_label,
                ButtonVariant::Primary,
                move || value.get().trim().is_empty(),
                on_confirm,
                on_cancel,
            )),
    )
}

pub struct ConfirmDialogProps {
    pub title: String,
    pub description: String,
    pub confirm_label: String,
    pub confirm_variant: ButtonVariant,
    pub on_confirm: Rc<dyn Fn()>,
    pub on_cancel: Rc<dyn Fn()>,
}

pub fn confirm_dialog(props: ConfirmDialogProps) -> impl IntoElement {
    overlay_dialog(
        props.title,
        props.description,
        {
            let on_cancel = props.on_cancel.clone();
            move || on_cancel()
        },
        dialog_actions(
            props.confirm_label,
            props.confirm_variant,
            || false,
            props.on_confirm,
            props.on_cancel,
        ),
    )
}

fn dialog_actions(
    confirm_label: String,
    confirm_variant: ButtonVariant,
    confirm_disabled: impl Fn() -> bool + 'static,
    on_confirm: Rc<dyn Fn()>,
    on_cancel: Rc<dyn Fn()>,
) -> impl IntoElement {
    view()
        .flex_row()
        .gap_2()
        .child(ui_button(
            confirm_variant,
            ButtonSize::Medium,
            confirm_disabled,
            {
                let on_confirm = on_confirm;
                move || on_confirm()
            },
            text(confirm_label),
        ))
        .child(ui_button(
            ButtonVariant::Secondary,
            ButtonSize::Medium,
            || false,
            {
                let on_cancel = on_cancel;
                move || on_cancel()
            },
            text("Cancel"),
        ))
}
