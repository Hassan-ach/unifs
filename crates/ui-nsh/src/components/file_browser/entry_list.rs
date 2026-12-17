use std::rc::Rc;

use nsh_core::prelude::*;
use protocol::NodeSummary;
use types::NodeKind;

use crate::ui::{actions_for_entry, file_row, FileRowAction, FileRowProps};

use super::signals::{BrowseFrame, BrowserSignals, PendingDelete, PendingRename};

pub fn entry_list(
    browser: BrowserSignals,
    start_download: Rc<dyn Fn(NodeSummary)>,
) -> impl IntoElement {
    scroll().flex_1().child(view().flex_col().gap_1().child(each(
        move || browser.search_results.get().unwrap_or_else(|| browser.entries.get()),
        |entry| entry.node_id,
        move |entry, _index| {
            let browser = browser.clone();
            let summary = entry.get();
            let on_open_folder = if summary.kind == NodeKind::Folder {
                let summary = summary.clone();
                let browser = browser.clone();
                Some(Rc::new(move || {
                    browser.search_results.set(None);
                    let mut trail = browser.breadcrumb.get();
                    trail.push(BrowseFrame {
                        folder_id: summary.node_id,
                        label: summary.name.clone(),
                    });
                    browser.go_to_folder(summary.node_id, trail);
                }) as Rc<dyn Fn()>)
            } else {
                None
            };
            let summary_for_select = summary.clone();
            let summary_for_menu = summary.clone();
            let start_download = start_download.clone();
            let on_select_browser = browser.clone();
            let on_select = Rc::new(move |action: FileRowAction| {
                let summary = summary_for_select.clone();
                match action {
                    FileRowAction::Download => start_download(summary),
                    FileRowAction::Rename => {
                        on_select_browser.folder_dialog_open.set(false);
                        on_select_browser.pending_delete.set(None);
                        on_select_browser.rename_input.set(summary.name.clone());
                        on_select_browser.pending_rename.set(Some(PendingRename {
                            node_id: summary.node_id,
                            name: summary.name.clone(),
                        }));
                    }
                    FileRowAction::Delete => {
                        on_select_browser.folder_dialog_open.set(false);
                        on_select_browser.pending_rename.set(None);
                        on_select_browser.pending_delete.set(Some(PendingDelete {
                            node_id: summary.node_id,
                            name: summary.name.clone(),
                        }));
                    }
                    FileRowAction::Move => {
                        on_select_browser
                            .moving_item
                            .set(Some((summary.node_id, summary.name.clone())));
                    }
                }
            });
            let menu_items =
                Rc::new(move || actions_for_entry(&summary_for_menu, on_select.clone()));
            file_row(FileRowProps { summary, menu_items, on_open_folder })
        },
    )))
}
