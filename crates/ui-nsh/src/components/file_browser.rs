use std::rc::Rc;

use nsh_core::file_dialog::{OpenDialog, SaveDialog};
use nsh_core::prelude::*;
use protocol::{Command, FileDetail, NodeSummary, Query, QueryResult, RequestEvent};
use types::{NodeId, NodeKind};

use crate::services::protocol_ui::{
    await_terminal_command, run_query, structured_error, vault_root_id,
};
use crate::state::AppState;
use crate::ui::{
    button as ui_button, error_banner, input, list_item, ButtonSize, ButtonVariant, ListItemKind,
    ListItemProps,
};

pub struct FileBrowserProps {
    pub state: AppState,
}

#[derive(Clone, PartialEq, Eq)]
struct BrowseFrame {
    folder_id: NodeId,
    label: String,
}

pub fn file_browser(props: FileBrowserProps) -> impl IntoElement {
    let state = props.state;

    let current_folder = signal(vault_root_id());
    let breadcrumb = signal(vec![BrowseFrame {
        folder_id: vault_root_id(),
        label: "Vault".to_owned(),
    }]);
    let entries = signal(Vec::<NodeSummary>::new());
    let local_error = signal(None::<String>);
    let create_name = signal(String::new());
    let selected_id = signal(None::<NodeId>);
    let rename_name = signal(String::new());
    let delete_armed = signal(false);
    let loading = signal(false);

    let file_detail = signal(None::<FileDetail>);
    let file_detail_error = signal(None::<String>);
    let state_for_detail = state.clone();
    effect(move || {
        let connected = state_for_detail.connection_status().get().is_connected();
        let file_id = selected_id.get();
        if !connected {
            file_detail.set(None);
            file_detail_error.set(None);
            return;
        }
        let Some(file_id) = file_id else {
            file_detail.set(None);
            file_detail_error.set(None);
            return;
        };
        let client = state_for_detail.daemon_client();
        let file_detail = file_detail;
        let file_detail_error = file_detail_error;
        spawn(async move {
            match run_query(&client, Query::GetFile { file_id }, |result| match result {
                QueryResult::File(detail) => Ok(detail),
                _ => Err("unexpected file detail reply".to_owned()),
            })
            .await
            {
                Ok(detail) => {
                    file_detail.set(Some(detail));
                    file_detail_error.set(None);
                }
                Err(message) => file_detail_error.set(Some(message)),
            }
        });
    });

    effect(move || {
        delete_armed.set(false);
        let Some(file_id) = selected_id.get() else {
            rename_name.set(String::new());
            return;
        };
        let name = entries
            .get()
            .into_iter()
            .find(|entry| entry.node_id == file_id)
            .map(|entry| entry.name.clone())
            .unwrap_or_default();
        rename_name.set(name);
    });

    let reload: Rc<dyn Fn()> = {
        let state = state.clone();
        let current_folder = current_folder;
        let entries = entries;
        let local_error = local_error;
        let loading = loading;
        Rc::new(move || {
            let parent_id = current_folder.get();
            let client = state.daemon_client();
            loading.set(true);
            local_error.set(None);
            spawn(async move {
                let result = run_query(&client, Query::ListFolder { parent_id }, |reply| match reply
                {
                    QueryResult::FolderListing(listing) => Ok(listing.entries),
                    _ => Err("unexpected folder listing reply".to_owned()),
                })
                .await;
                loading.set(false);
                match result {
                    Ok(list) => entries.set(list),
                    Err(message) => local_error.set(Some(message)),
                }
            });
        })
    };

    spawn({
        let reload = reload.clone();
        async move {
            reload();
        }
    });

    let go_to_folder = {
        let reload = reload.clone();
        let current_folder = current_folder;
        let breadcrumb = breadcrumb;
        Rc::new(move |folder_id: NodeId, _label: String, trail: Vec<BrowseFrame>| {
            current_folder.set(folder_id);
            breadcrumb.set(trail);
            selected_id.set(None);
            reload();
        })
    };

    let on_create_folder = {
        let state = state.clone();
        let reload = reload.clone();
        let current_folder = current_folder;
        let create_name = create_name;
        let local_error = local_error;
        move || {
            let name = create_name.get();
            local_error.set(None);
            if name.is_empty() {
                local_error.set(Some("Folder name cannot be empty".to_owned()));
                return;
            }
            let parent = current_folder.get();
            let client = state.daemon_client();
            let reload = reload.clone();
            spawn(async move {
                match client.submit_command(Command::CreateFolder { parent_id: parent, name }) {
                    Ok(handle) => match await_terminal_command(&handle).await {
                        Ok(RequestEvent::Completed(_)) => {
                            create_name.set(String::new());
                            reload();
                        }
                        Ok(RequestEvent::Failed(error)) => {
                            local_error.set(Some(structured_error(&error).message()));
                        }
                        Ok(_) => local_error.set(Some("Unexpected create-folder response".to_owned())),
                        Err(message) => local_error.set(Some(message)),
                    },
                    Err(e) => local_error.set(Some(format!("cannot create folder: {e}"))),
                }
            });
        }
    };

    let on_upload = {
        let state = state.clone();
        let reload = reload.clone();
        let current_folder = current_folder;
        let local_error = local_error;
        move || {
            let parent = current_folder.get();
            let client = state.daemon_client();
            let reload = reload.clone();
            spawn(async move {
                let picked =
                    pick_paths(OpenDialog::files().multiple(true).title("Upload files")).await;
                let paths = match picked {
                    Ok(Some(paths)) if !paths.is_empty() => paths,
                    Ok(_) => return,
                    Err(message) => {
                        local_error.set(Some(message));
                        return;
                    }
                };
                match client.submit_command(Command::UploadFiles {
                    parent_id: parent,
                    paths,
                    encryption: None,
                }) {
                    Ok(handle) => match await_terminal_command(&handle).await {
                        Ok(RequestEvent::Completed(_)) => reload(),
                        Ok(RequestEvent::Failed(error)) => {
                            local_error.set(Some(structured_error(&error).message()));
                        }
                        Ok(_) => local_error.set(Some("Unexpected upload response".to_owned())),
                        Err(message) => local_error.set(Some(message)),
                    },
                    Err(e) => local_error.set(Some(format!("cannot upload: {e}"))),
                }
            });
        }
    };

    let on_download = {
        let state = state.clone();
        let entries = entries;
        let selected_id = selected_id;
        let local_error = local_error;
        move || {
            let Some(file_id) = selected_id.get() else {
                local_error.set(Some("Select a file to download".to_owned()));
                return;
            };
            let Some(entry) = entries.get().into_iter().find(|e| e.node_id == file_id) else {
                local_error.set(Some("Selected file is no longer in this folder".to_owned()));
                return;
            };
            if entry.kind != NodeKind::File {
                local_error.set(Some("Only files can be downloaded".to_owned()));
                return;
            }
            let client = state.daemon_client();
            let file_name = entry.name.clone();
            spawn(async move {
                let destination = match pick_save_path(
                    SaveDialog::new().file_name(file_name).title("Save file"),
                )
                .await
                {
                    Ok(Some(path)) => path,
                    Ok(None) => return,
                    Err(message) => {
                        local_error.set(Some(message));
                        return;
                    }
                };
                match client.submit_command(Command::DownloadFile { file_id, destination }) {
                    Ok(handle) => match await_terminal_command(&handle).await {
                        Ok(RequestEvent::Completed(_)) => {}
                        Ok(RequestEvent::Failed(error)) => {
                            local_error.set(Some(structured_error(&error).message()));
                        }
                        Ok(_) => local_error.set(Some("Unexpected download response".to_owned())),
                        Err(message) => local_error.set(Some(message)),
                    },
                    Err(e) => local_error.set(Some(format!("cannot download: {e}"))),
                }
            });
        }
    };

    let perform_delete: Rc<dyn Fn()> = Rc::new({
        let state = state.clone();
        let reload = reload.clone();
        let selected_id = selected_id;
        let delete_armed = delete_armed;
        let local_error = local_error;
        move || {
            let Some(node_id) = selected_id.get() else {
                local_error.set(Some("Select an item to delete".to_owned()));
                return;
            };
            let client = state.daemon_client();
            let reload = reload.clone();
            spawn(async move {
                match client.submit_command(Command::Delete { node_id }) {
                    Ok(handle) => match await_terminal_command(&handle).await {
                        Ok(RequestEvent::Completed(_)) => {
                            selected_id.set(None);
                            delete_armed.set(false);
                            reload();
                        }
                        Ok(RequestEvent::Failed(error)) => {
                            local_error.set(Some(structured_error(&error).message()));
                        }
                        Ok(_) => local_error.set(Some("Unexpected delete response".to_owned())),
                        Err(message) => local_error.set(Some(message)),
                    },
                    Err(e) => local_error.set(Some(format!("cannot delete: {e}"))),
                }
            });
        }
    });

    let on_delete: Rc<dyn Fn()> = Rc::new({
        let delete_armed = delete_armed;
        let perform_delete = perform_delete.clone();
        move || {
            if !delete_armed.get() {
                delete_armed.set(true);
                return;
            }
            perform_delete();
        }
    });

    let on_rename: Rc<dyn Fn()> = Rc::new({
        let state = state.clone();
        let reload = reload.clone();
        let selected_id = selected_id;
        let rename_name = rename_name;
        let local_error = local_error;
        move || {
            let Some(node_id) = selected_id.get() else {
                local_error.set(Some("Select an item to rename".to_owned()));
                return;
            };
            let new_name = rename_name.get();
            if new_name.is_empty() {
                local_error.set(Some("Name cannot be empty".to_owned()));
                return;
            }
            let client = state.daemon_client();
            let reload = reload.clone();
            spawn(async move {
                match client.submit_command(Command::Rename { node_id, new_name }) {
                    Ok(handle) => match await_terminal_command(&handle).await {
                        Ok(RequestEvent::Completed(_)) => reload(),
                        Ok(RequestEvent::Failed(error)) => {
                            local_error.set(Some(structured_error(&error).message()));
                        }
                        Ok(_) => local_error.set(Some("Unexpected rename response".to_owned())),
                        Err(message) => local_error.set(Some(message)),
                    },
                    Err(e) => local_error.set(Some(format!("cannot rename: {e}"))),
                }
            });
        }
    });

    let on_move_here = {
        let state = state.clone();
        let reload = reload.clone();
        let current_folder = current_folder;
        let entries = entries;
        let selected_id = selected_id;
        let local_error = local_error;
        move || {
            let Some(node_id) = selected_id.get() else {
                local_error.set(Some("Select an item to move".to_owned()));
                return;
            };
            let new_parent_id = current_folder.get();
            let already_here = entries
                .get()
                .into_iter()
                .find(|entry| entry.node_id == node_id)
                .and_then(|entry| entry.parent_id)
                .is_some_and(|parent| parent == new_parent_id);
            if already_here {
                local_error.set(Some("Item is already in this folder".to_owned()));
                return;
            }
            let client = state.daemon_client();
            let reload = reload.clone();
            spawn(async move {
                match client
                    .submit_command(Command::Move { node_id, new_parent_id })
                {
                    Ok(handle) => match await_terminal_command(&handle).await {
                        Ok(RequestEvent::Completed(_)) => reload(),
                        Ok(RequestEvent::Failed(error)) => {
                            local_error.set(Some(structured_error(&error).message()));
                        }
                        Ok(_) => local_error.set(Some("Unexpected move response".to_owned())),
                        Err(message) => local_error.set(Some(message)),
                    },
                    Err(e) => local_error.set(Some(format!("cannot move: {e}"))),
                }
            });
        }
    };

    view()
        .flex_1()
        .flex_col()
        .bg(move || nsh_base::theme().background)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .p_4()
                .bg(move || nsh_base::theme().card)
                .border_b_1()
                .border_color(move || nsh_base::theme().border)
                .child(text("Files").text_lg().font_weight(FontWeight::SEMIBOLD))
                .child(view().flex_1())
                .child(ui_button(
                    ButtonVariant::Secondary,
                    ButtonSize::Medium,
                    false,
                    {
                        let go_to_folder = go_to_folder.clone();
                        let breadcrumb = breadcrumb;
                        move || {
                            let trail = breadcrumb.get();
                            if trail.len() <= 1 {
                                return;
                            }
                            let parent_frame = trail[trail.len() - 2].clone();
                            let mut next = trail;
                            next.pop();
                            go_to_folder(parent_frame.folder_id, parent_frame.label, next);
                        }
                    },
                    text("Up"),
                ))
                .child(ui_button(
                    ButtonVariant::Secondary,
                    ButtonSize::Medium,
                    false,
                    on_upload,
                    text("Upload"),
                ))
                .child(ui_button(
                    ButtonVariant::Secondary,
                    ButtonSize::Medium,
                    false,
                    on_download,
                    text("Download"),
                ))
                .child(ui_button(
                    ButtonVariant::Secondary,
                    ButtonSize::Medium,
                    false,
                    on_move_here,
                    text("Move here"),
                ))
                .child(when(
                    move || !delete_armed.get(),
                    {
                        let on_delete = on_delete.clone();
                        move || {
                            ui_button(
                                ButtonVariant::Destructive,
                                ButtonSize::Medium,
                                false,
                                {
                                    let on_delete = on_delete.clone();
                                    move || on_delete()
                                },
                                text("Delete"),
                            )
                        }
                    },
                ))
                .child(when(
                    move || delete_armed.get(),
                    {
                        let on_delete = on_delete.clone();
                        move || {
                            ui_button(
                                ButtonVariant::Destructive,
                                ButtonSize::Medium,
                                false,
                                {
                                    let on_delete = on_delete.clone();
                                    move || on_delete()
                                },
                                text("Confirm delete"),
                            )
                        }
                    },
                ))
                .child(when(
                    move || delete_armed.get(),
                    move || {
                        ui_button(
                            ButtonVariant::Secondary,
                            ButtonSize::Medium,
                            false,
                            move || delete_armed.set(false),
                            text("Cancel delete"),
                        )
                    },
                )),
        )
        .child(
            view()
                .flex_1()
                .flex_col()
                .gap_3()
                .p_4()
                .child({
                    let go_to_folder = go_to_folder.clone();
                    let breadcrumb = breadcrumb;
                    view().flex_row().flex_wrap().gap_2().child(each(
                        breadcrumb,
                        |frame| frame.folder_id,
                        move |frame, _index| {
                            let go_to_folder = go_to_folder.clone();
                            let breadcrumb = breadcrumb;
                            ui_button(
                                ButtonVariant::Secondary,
                                ButtonSize::Small,
                                false,
                                move || {
                                    let trail = breadcrumb.get();
                                    let Some(index) =
                                        trail.iter().position(|f| f.folder_id == frame.get().folder_id)
                                    else {
                                        return;
                                    };
                                    let next = trail[..=index].to_vec();
                                    let target = next[index].clone();
                                    go_to_folder(target.folder_id, target.label, next);
                                },
                                text(move || frame.get().label.clone()),
                            )
                        },
                    ))
                })
                .child(
                    view()
                        .flex_row()
                        .gap_2()
                        .child(input(input::InputProps {
                            placeholder: "New folder name".to_owned(),
                            value: create_name,
                            masked: false,
                        }))
                        .child(ui_button(
                            ButtonVariant::Primary,
                            ButtonSize::Medium,
                            false,
                            on_create_folder,
                            text("Create folder"),
                        )),
                )
                .child(when(
                    move || selected_id.get().is_some(),
                    {
                        let on_rename = on_rename.clone();
                        move || {
                            view()
                                .flex_row()
                                .gap_2()
                                .child(input(input::InputProps {
                                    placeholder: "Rename selected item".to_owned(),
                                    value: rename_name,
                                    masked: false,
                                }))
                                .child(ui_button(
                                    ButtonVariant::Secondary,
                                    ButtonSize::Medium,
                                    false,
                                    {
                                        let on_rename = on_rename.clone();
                                        move || on_rename()
                                    },
                                    text("Rename"),
                                ))
                        }
                    },
                ))
                .when_some(file_detail.get(), |this, detail| {
                    this.child(file_inspector(detail))
                })
                .when_some(file_detail_error.get(), |this, message| this.child(error_banner(message)))
                .when_some(loading.get().then_some(()), |this, _| {
                    this.child(
                        text("Loading…")
                            .text_sm()
                            .text_color(move || nsh_base::theme().muted_foreground),
                    )
                })
                .when_some(local_error.get(), |this, message| this.child(error_banner(message)))
                .child({
                    let _selection = selected_id.get();
                    let go_to_folder = go_to_folder.clone();
                    let breadcrumb = breadcrumb;
                    let selected_id = selected_id;
                    view().flex_1().flex_col().gap_1().child(each(
                        entries,
                        |entry| entry.node_id,
                        move |entry, _index| {
                            let go_to_folder = go_to_folder.clone();
                            let breadcrumb = breadcrumb;
                            let selected_id = selected_id;
                            let summary = entry.get();
                            let node_id = summary.node_id;
                            let is_folder = summary.kind == NodeKind::Folder;
                            let name = summary.name.clone();
                            let size = summary.size_bytes;
                            list_item(ListItemProps {
                                kind: if is_folder {
                                    ListItemKind::Folder
                                } else {
                                    ListItemKind::File
                                },
                                name,
                                size,
                                selected: selected_id.get() == Some(node_id),
                                on_press: Box::new(move || {
                                    let summary = entry.get();
                                    if summary.kind == NodeKind::Folder {
                                        let mut trail = breadcrumb.get();
                                        trail.push(BrowseFrame {
                                            folder_id: summary.node_id,
                                            label: summary.name.clone(),
                                        });
                                        go_to_folder(
                                            summary.node_id,
                                            summary.name.clone(),
                                            trail,
                                        );
                                    } else {
                                        selected_id.set(Some(summary.node_id));
                                    }
                                }),
                            })
                        },
                    ))
                }),
        )
}

fn file_inspector(detail: FileDetail) -> impl IntoElement {
    let mime = detail
        .mime_type
        .clone()
        .unwrap_or_else(|| "unknown".to_owned());
    let flagged = detail
        .flagged_reason
        .map(|reason| format!("{reason:?}"))
        .unwrap_or_else(|| "none".to_owned());
    view()
        .flex_col()
        .gap_1()
        .p_3()
        .rounded(move || nsh_base::theme().radius)
        .bg(move || nsh_base::theme().card)
        .border_1()
        .border_color(move || nsh_base::theme().border)
        .child(
            text("Selection")
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || nsh_base::theme().foreground),
        )
        .child(
            text(format!("MIME type: {mime}"))
                .text_xs()
                .text_color(move || nsh_base::theme().muted_foreground),
        )
        .child(
            text(format!("Flagged: {flagged}"))
                .text_xs()
                .text_color(move || nsh_base::theme().muted_foreground),
        )
        .child(
            text(format!("Parts: {}", detail.node.part_count))
                .text_xs()
                .text_color(move || nsh_base::theme().muted_foreground),
        )
}