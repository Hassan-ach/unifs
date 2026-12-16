//! `PasswordInput`: a masked password input with optional confirmation.
//! Built on `ui::Input`, never exposes raw colors.

use nsh_core::prelude::*;

use crate::ui::input;

/// Props for [`password_input`].
pub struct PasswordInputProps {
    pub label: String,
    pub placeholder: String,
    pub value: String,
    pub on_change: Box<dyn Fn(String)>,
    pub confirm: bool,
}

/// A masked password input. When `confirm` is true, shows a second input for
/// password confirmation.
pub fn password_input(props: PasswordInputProps) -> impl IntoElement {
    view()
        .flex_col()
        .gap_2()
        .child(
            view()
                .flex_col()
                .gap_1()
                .child(
                    text(props.label.clone())
                        .text_sm()
                        .text_color(move || nsh_base::theme().muted_foreground),
                )
                .child(input(input::InputProps {
                    placeholder: props.placeholder.clone(),
                    value: props.value.clone(),
                    on_change: Box::new(move |v| (props.on_change)(v)),
                    masked: true,
                })),
        )
        .when_some(props.confirm.then_some(()), |this, _| {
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
                        value: String::new(),
                        on_change: Box::new(|_| {}),
                        masked: true,
                    })),
            )
        })
}
