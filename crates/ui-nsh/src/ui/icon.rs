use crate::ui::theme;
use nsh_core::element::{svg, ImageSrc};
use nsh_core::prelude::*;

const ELLIPSIS_VERTICAL: &str = concat!(
    r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
    r#"<circle cx="12" cy="5" r="1"/><circle cx="12" cy="12" r="1"/><circle cx="12" cy="19" r="1"/>"#,
    r#"</svg>"#,
);

pub fn icon_ellipsis() -> impl IntoElement {
    svg(ImageSrc::svg_markup(ELLIPSIS_VERTICAL))
        .size(px(16.0))
        .text_color(move || theme().foreground)
}
