use nsh_core::prelude::*;

pub struct InputProps {
    pub placeholder: String,
    pub value: Signal<String>,
    pub masked: bool,
}

pub fn input(props: InputProps) -> impl IntoElement {
    let value = props.value;
    nsh_base::input()
        .placeholder(&props.placeholder)
        .value(move || value.get())
        .masked(props.masked)
        .on_change(move |text: &str| value.set(text.to_owned()))
}