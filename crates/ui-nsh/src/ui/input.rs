use std::rc::Rc;

use nsh_base::input as base_input;

use crate::ui::theme;
use nsh_core::prelude::*;

pub struct InputProps {
    pub placeholder: String,
    pub value: Signal<String>,
    pub masked: bool,
}

pub fn input(props: InputProps) -> impl IntoElement {
    field(props, None)
}

pub fn input_submit(props: InputProps, on_submit: impl Fn() + 'static) -> impl IntoElement {
    field(props, Some(Rc::new(on_submit) as Rc<dyn Fn()>))
}

fn field(props: InputProps, on_submit: Option<Rc<dyn Fn()>>) -> impl IntoElement {
    let value = props.value;
    base_input()
        .placeholder(&props.placeholder)
        .placeholder_color(|| color(theme().muted_foreground))
        .caret_color(|| color(theme().primary))
        .value(move || value.get())
        .masked(props.masked)
        .on_change(move |text: &str| value.set(text.to_owned()))
        .on_submit(move |_: &str| {
            if let Some(on_submit) = on_submit.clone() {
                on_submit();
            }
        })
        .h(px(36.0))
        .px(px(12.0))
        .text_sm()
        .text_color(move || theme().foreground)
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().input)
        .bg(move || theme().background)
        .focus(|s| s.border_color(move || theme().ring))
}
