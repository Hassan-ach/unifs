use nsh_core::prelude::*;

use crate::ui::error_banner;
use crate::ui::theme::success;

pub fn error_notice(message: Signal<Option<String>>) -> impl IntoElement {
    when(move || message.get().is_some(), move || error_banner(message.get().unwrap_or_default()))
}

pub fn ok_notice(message: Signal<Option<String>>) -> impl IntoElement {
    when(
        move || message.get().is_some(),
        move || text(message.get().unwrap_or_default()).text_sm().text_color(success),
    )
}
