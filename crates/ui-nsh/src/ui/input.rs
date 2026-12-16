//! `Input`: a styled text input built on `nsh/base`'s `input`.
//! Takes `placeholder`, `value`, `on_change`, `masked` — never raw colors or radii.

use nsh_core::prelude::*;

/// Props for [`input`].
pub struct InputProps {
    pub placeholder: String,
    pub value: String,
    pub on_change: Box<dyn Fn(String)>,
    pub masked: bool,
}

/// A styled text input built on `nsh/base`'s `input`.
///
/// Consumers provide placeholder, value, change handler and masked state;
/// styling comes from the theme.
pub fn input(props: InputProps) -> impl IntoElement {
    nsh_base::input()
        .placeholder(&props.placeholder)
        .value(&props.value)
        .masked(props.masked)
        .on_change(move |e: &str| (props.on_change)(e.to_owned()))
}
