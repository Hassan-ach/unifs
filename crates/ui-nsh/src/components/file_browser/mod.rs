use std::rc::Rc;

use nsh_core::prelude::*;
use protocol::NodeSummary;
use types::NodeId;

use crate::state::AppState;
use crate::ui::theme;
use crate::ui::{button as ui_button, error_notice, ButtonSize, ButtonVariant};

mod actions;
mod dialogs;
mod entry_list;
mod path_row;
mod signals;
mod toolbar;

use signals::BrowserSignals;

pub struct FileBrowserProps {
    pub state: AppState,
}

pub fn file_browser(props: FileBrowserProps) -> impl IntoElement {
    let state = props.state;
    let browser = BrowserSignals::new();
    browser.mount_effects(&state);

    let on_create_folder = {
        let browser = browser.clone();
        let state = state.clone();
        Rc::new(move || browser.create_folder(&state))
    };
    let on_upload = {
        let browser = browser.clone();
        let state = state.clone();
        move || browser.upload(&state)
    };
    let perform_delete = {
        let browser = browser.clone();
        let state = state.clone();
        Rc::new(move |node_id: NodeId| browser.delete_node(&state, node_id))
    };
    let start_download = {
        let browser = browser.clone();
        let state = state.clone();
        Rc::new(move |summary: NodeSummary| browser.download(&state, summary))
    };
    let confirm_rename = {
        let browser = browser.clone();
        let state = state.clone();
        Rc::new(move || browser.confirm_rename(&state))
    };
    let complete_move = {
        let browser = browser.clone();
        let state = state.clone();
        Rc::new(move || browser.complete_move(&state))
    };

    let toolbar_browser = browser.clone();
    let new_folder_browser = browser.clone();
    let rename_browser = browser.clone();
    let delete_browser = browser.clone();
    let path_browser = browser.clone();
    let moving_browser = browser.clone();
    let search_browser = browser.clone();
    let loading_browser = browser.clone();
    let empty_folder_browser = browser.clone();
    let empty_search_browser = browser.clone();
    let list_browser = browser.clone();

    view()
        .flex_1()
        .flex_col()
        .min_h(px(0.0))
        .bg(move || theme().background)
        .child(toolbar::toolbar(
            toolbar_browser.clone(),
            move || {
                toolbar_browser.pending_rename.set(None);
                toolbar_browser.pending_delete.set(None);
                toolbar_browser.create_name.set(String::new());
                toolbar_browser.folder_dialog_open.set(true);
            },
            on_upload,
            complete_move.clone(),
        ))
        .child(when(move || new_folder_browser.folder_dialog_open.get(), {
            let new_folder_browser = new_folder_browser.clone();
            let on_create_folder = on_create_folder.clone();
            move || dialogs::new_folder_dialog(new_folder_browser.clone(), on_create_folder.clone())
        }))
        .child(when(move || rename_browser.pending_rename.get().is_some(), {
            let rename_browser = rename_browser.clone();
            let confirm_rename = confirm_rename.clone();
            move || dialogs::rename_dialog(rename_browser.clone(), confirm_rename.clone())
        }))
        .child(when(move || delete_browser.pending_delete.get().is_some(), {
            let delete_browser = delete_browser.clone();
            let perform_delete = perform_delete.clone();
            move || dialogs::delete_dialog(delete_browser.clone(), perform_delete.clone())
        }))
        .child(
            view()
                .flex_1()
                .flex_col()
                .min_h(px(0.0))
                .gap_3()
                .p_4()
                .child(path_row::path_row(path_browser))
                .child(when(
                    move || moving_browser.moving_item.get().is_some(),
                    move || {
                        let name = moving_browser
                            .moving_item
                            .get()
                            .map(|(_, name)| name)
                            .unwrap_or_default();
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .p_3()
                            .rounded(move || theme().radius)
                            .bg(move || theme().card)
                            .border_1()
                            .border_color(move || theme().border)
                            .child(
                                text(format!(
                                    "Moving “{name}” — open the destination folder, then Move here."
                                ))
                                .text_sm()
                                .flex_1(),
                            )
                            .child(ui_button(
                                ButtonVariant::Secondary,
                                ButtonSize::Small,
                                || false,
                                move || moving_browser.moving_item.set(None),
                                text("Cancel"),
                            ))
                    },
                ))
                .child(when(
                    move || search_browser.search_results.get().is_some(),
                    move || {
                        let count =
                            search_browser.search_results.get().map(|rows| rows.len()).unwrap_or(0);
                        text(format!("Search results ({count})"))
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().muted_foreground)
                    },
                ))
                .child(when(
                    move || loading_browser.loading.get() || loading_browser.searching.get(),
                    || text("Loading…").text_sm().text_color(move || theme().muted_foreground),
                ))
                .child(error_notice(browser.local_error))
                .child(when(
                    move || {
                        !empty_search_browser.loading.get()
                            && !empty_search_browser.searching.get()
                            && empty_search_browser
                                .search_results
                                .get()
                                .map(|rows| rows.is_empty())
                                .unwrap_or(false)
                    },
                    || {
                        text("No matching files or folders.")
                            .text_sm()
                            .text_color(move || theme().muted_foreground)
                    },
                ))
                .child(when(
                    move || {
                        !empty_folder_browser.loading.get()
                            && empty_folder_browser.search_results.get().is_none()
                            && empty_folder_browser.entries.get().is_empty()
                    },
                    || {
                        text("This folder is empty.")
                            .text_sm()
                            .text_color(move || theme().muted_foreground)
                    },
                ))
                .child(entry_list::entry_list(list_browser, start_download)),
        )
}
