use nsh_core::prelude::*;

use crate::ui::input;

pub struct PasswordInputProps {
    pub label: String,
    pub placeholder: String,
    pub value: String,
    pub on_change: Box<dyn Fn(String)>,
    pub confirm: bool,
    pub confirm_value: String,
    pub on_confirm_change: Box<dyn Fn(String)>,
}

pub fn password_input(props: PasswordInputProps) -> impl IntoElement {
    let PasswordInputProps {
        label,
        placeholder,
        value,
        on_change,
        confirm,
        confirm_value,
        on_confirm_change,
    } = props;

    view()
        .flex_col()
        .gap_2()
        .child(
            view()
                .flex_col()
                .gap_1()
                .child(
                    text(label)
                        .text_sm()
                        .text_color(move || nsh_base::theme().muted_foreground),
                )
                .child(input(input::InputProps {
                    placeholder,
                    value,
                    on_change: Box::new(move |v| on_change(v)),
                    masked: true,
                })),
        )
        .when_some(confirm.then_some(()), |this, _| {
            this.child(
                view()
                    .flex_col()
                    .gap_1()
                    .child(
                        text("Confirm password")
                            .text_sm()
                            .text_color(move || nsh_base::theme().muted_foreground),
                    )
                    .child(input(input::InputProps {
                        placeholder: "Confirm password".to_owned(),
                        value: confirm_value,
                        on_change: Box::new(move |v| on_confirm_change(v)),
                        masked: true,
                    })),
            )
        })
}