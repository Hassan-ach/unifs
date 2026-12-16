use nsh_base::theme;
use nsh_core::prelude::*;

use crate::services::format::format_bytes;
use crate::ui::{button as ui_button, ButtonSize, ButtonVariant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListItemKind {
    Folder,
    File,
}

pub struct ListItemProps {
    pub kind: ListItemKind,
    pub name: String,
    pub size: Option<u64>,
    pub selected: bool,
    pub on_press: Box<dyn Fn() + 'static>,
}

pub fn list_item(props: ListItemProps) -> impl IntoElement {
    let ListItemProps { kind, name, size, selected, on_press } = props;
    let kind_label = match kind {
        ListItemKind::Folder => "Folder",
        ListItemKind::File => "File",
    };
    let size_line = size.map(format_bytes);
    let accent_folder = kind == ListItemKind::Folder;

    ui_button(
        ButtonVariant::Secondary,
        ButtonSize::Medium,
        false,
        move || on_press(),
        view()
            .flex_row()
            .items_center()
            .gap_3()
            .p_3()
            .flex_1()
            .bg(move || {
                if selected {
                    theme().accent.opacity(0.15)
                } else {
                    theme().background
                }
            })
            .child(
                text(kind_label)
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().muted_foreground),
            )
            .child(
                view()
                    .flex_col()
                    .gap_1()
                    .flex_1()
                    .child(
                        text(name)
                            .text_sm()
                            .text_color(move || {
                                if accent_folder {
                                    theme().primary
                                } else {
                                    theme().foreground
                                }
                            }),
                    )
                    .when_some(size_line, |this, line| {
                        this.child(
                            text(line)
                                .text_xs()
                                .text_color(move || theme().muted_foreground),
                        )
                    }),
            ),
    )
}