use std::rc::Rc;

use nsh_core::element::desktop::MenuItem;
use nsh_core::prelude::*;
use nsh_base::theme;
use protocol::NodeSummary;
use types::NodeKind;

use crate::services::format::format_bytes;
use crate::ui::popup_menu;

pub enum FileRowAction {
    Download,
    Rename,
    Move,
    Delete,
}

pub struct FileRowProps {
    pub summary: NodeSummary,
    pub menu_items: Rc<dyn Fn() -> Vec<MenuItem>>,
    pub on_open_folder: Option<Rc<dyn Fn()>>,
}

pub fn file_row(props: FileRowProps) -> impl IntoElement {
    let is_folder = props.summary.kind == NodeKind::Folder;
    let kind_label = if is_folder { "Folder" } else { "File" };
    let name = props.summary.name.clone();
    let size_line = if is_folder {
        None
    } else {
        props.summary.size_bytes.map(format_bytes)
    };
    let on_open = props.on_open_folder;
    let menu_items = props.menu_items;

    let main = view()
        .flex_row()
        .items_center()
        .gap_3()
        .flex_1()
        .p_3()
        .rounded(move || theme().radius)
        .bg(move || theme().background)
        .hover(|s| s.bg(move || theme().muted.opacity(0.6)))
        .when_some(on_open.clone(), |this, open| {
            this.on_press(move || open())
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
                            if is_folder {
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
        );

    popup_menu::context_menu_layer(
        menu_items.clone(),
        view()
            .flex_row()
            .items_center()
            .gap_1()
            .rounded(move || theme().radius)
            .border_1()
            .border_color(move || theme().border)
            .bg(move || theme().card)
            .child(main)
            .child(popup_menu::overflow_trigger("More", menu_items)),
    )
}

pub fn menu_item(label: &'static str, destructive: bool, action: Rc<dyn Fn()>) -> MenuItem {
    let action = action.clone();
    let mut item = MenuItem::new(label).on_select(move || action());
    if destructive {
        item = item.destructive(true);
    }
    item
}

pub fn actions_for_entry(summary: &NodeSummary, on_select: Rc<dyn Fn(FileRowAction)>) -> Vec<MenuItem> {
    let mut items = Vec::new();
    if summary.kind == NodeKind::File {
        let on_select = on_select.clone();
        items.push(menu_item(
            "Download",
            false,
            Rc::new(move || on_select(FileRowAction::Download)),
        ));
    }
    {
        let on_select = on_select.clone();
        items.push(menu_item(
            "Rename",
            false,
            Rc::new(move || on_select(FileRowAction::Rename)),
        ));
    }
    {
        let on_select = on_select.clone();
        items.push(menu_item(
            "Move…",
            false,
            Rc::new(move || on_select(FileRowAction::Move)),
        ));
    }
    {
        let on_select = on_select.clone();
        items.push(menu_item(
            "Delete",
            true,
            Rc::new(move || on_select(FileRowAction::Delete)),
        ));
    }
    items
}