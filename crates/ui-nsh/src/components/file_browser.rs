use std::rc::Rc;

use nsh_core::file_dialog::{OpenDialog, SaveDialog};
use nsh_core::prelude::*;
use protocol::{Command, NodeSummary, Query, QueryResult};
use types::{NodeId, NodeKind};

use crate::services::daemon_command::run_command;
use crate::services::protocol_ui::{run_query, vault_root_id};
use crate::state::AppState;
use crate::ui::{
    actions_for_entry, breadcrumb::folder_breadcrumb, button as ui_button, error_banner, file_row,
    input, BreadcrumbSegment, ButtonSize, ButtonVariant, FileRowAction, FileRowProps,
};

pub struct FileBrowserProps {
    pub state: AppState,
}

#[derive(Clone, PartialEq, Eq)]
struct BrowseFrame {
    folder_id: NodeId,
    label: String,
}

#[derive(Clone, PartialEq, Eq)]
struct PendingDelete {
    node_id: NodeId,
    name: String,
}

#[derive(Clone, PartialEq, Eq)]
struct PendingRename {
    node_id: NodeId,
    name: String,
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
    let loading = signal(false);
    let pending_delete = signal(None::<PendingDelete>);
    let pending_rename = signal(None::<PendingRename>);
    let rename_input = signal(String::new());
    let search_text = signal(String::new());
    let search_results = signal(None::<Vec<NodeSummary>>);
    let displayed_entries = signal(Vec::<NodeSummary>::new());
    let moving_item = signal(None::<(NodeId, String)>);

    effect(move || {
        let listing = entries.get();
        let search = search_results.get();
        displayed_entries.set(search.unwrap_or(listing));
    });

    let reload: Rc<dyn Fn()> = {
        let state = state.clone();
        let current_folder = current_folder;
        let entries = entries;
        let local_error = local_error;
        let loading = loading;
        let search_results = search_results;
        Rc::new(move || {
            search_results.set(None);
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
        Rc::new(move |folder_id: NodeId, trail: Vec<BrowseFrame>| {
            current_folder.set(folder_id);
            breadcrumb.set(trail);
            pending_delete.set(None);
            pending_rename.set(None);
            moving_item.set(None);
            reload();
        })
    };

    let on_search = {
        let state = state.clone();
        let search_text = search_text;
        let search_results = search_results;
        let local_error = local_error;
        move || {
            let text = search_text.get().trim().to_owned();
            if text.is_empty() {
                search_results.set(None);
                return;
            }
            let client = state.daemon_client();
            spawn(async move {
                match run_query(
                    &client,
                    Query::Search {
                        text: text.clone(),
                        limit: Some(100),
                    },
                    |reply| match reply {
                        QueryResult::SearchResults(results) => Ok(results.matches),
                        _ => Err("unexpected search reply".to_owned()),
                    },
                )
                .await
                {
                    Ok(matches) => {
                        search_results.set(Some(matches));
                        local_error.set(None);
                    }
                    Err(message) => local_error.set(Some(message)),
                }
            });
        }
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
                match run_command(&client, Command::CreateFolder { parent_id: parent, name }).await
                {
                    Ok(()) => {
                        create_name.set(String::new());
                        reload();
                    }
                    Err(message) => local_error.set(Some(message)),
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
                match run_command(
                    &client,
                    Command::UploadFiles {
                        parent_id: parent,
                        paths,
                        encryption: None,
                    },
                )
                .await
                {
                    Ok(()) => reload(),
                    Err(message) => local_error.set(Some(message)),
                }
            });
        }
    };

    let perform_delete = Rc::new({
        let state = state.clone();
        let reload = reload.clone();
        let pending_delete = pending_delete;
        let local_error = local_error;
        move |node_id: NodeId| {
            let client = state.daemon_client();
            let reload = reload.clone();
            spawn(async move {
                match run_command(&client, Command::Delete { node_id }).await {
                    Ok(()) => {
                        pending_delete.set(None);
                        reload();
                    }
                    Err(message) => local_error.set(Some(message)),
                }
            });
        }
    });

    let start_download = Rc::new({
        let state = state.clone();
        let local_error = local_error;
        move |summary: NodeSummary| {
            if summary.kind != NodeKind::File {
                return;
            }
            let file_id = summary.node_id;
            let file_name = summary.name;
            let client = state.daemon_client();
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
                if let Err(message) =
                    run_command(&client, Command::DownloadFile { file_id, destination }).await
                {
                    local_error.set(Some(message));
                }
            });
        }
    });

    let confirm_rename: Rc<dyn Fn()> = {
        let state = state.clone();
        let reload = reload.clone();
        let pending_rename = pending_rename;
        let rename_input = rename_input;
        let local_error = local_error;
        Rc::new(move || {
            let Some(target) = pending_rename.get() else {
                return;
            };
            let new_name = rename_input.get();
            if new_name.is_empty() {
                local_error.set(Some("Name cannot be empty".to_owned()));
                return;
            }
            let node_id = target.node_id;
            let client = state.daemon_client();
            let reload = reload.clone();
            spawn(async move {
                match run_command(&client, Command::Rename { node_id, new_name }).await {
                    Ok(()) => {
                        pending_rename.set(None);
                        rename_input.set(String::new());
                        reload();
                    }
                    Err(message) => local_error.set(Some(message)),
                }
            });
        })
    };

    let complete_move: Rc<dyn Fn()> = {
        let state = state.clone();
        let reload = reload.clone();
        let current_folder = current_folder;
        let moving_item = moving_item;
        let local_error = local_error;
        Rc::new(move || {
            let Some((node_id, _name)) = moving_item.get() else {
                return;
            };
            let new_parent_id = current_folder.get();
            let client = state.daemon_client();
            let reload = reload.clone();
            spawn(async move {
                match run_command(&client, Command::Move { node_id, new_parent_id }).await {
                    Ok(()) => {
                        moving_item.set(None);
                        reload();
                    }
                    Err(message) => local_error.set(Some(message)),
                }
            });
        })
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
                .child(
                    view()
                        .flex_1()
                        .min_w(px(120.0))
                        .child(input(input::InputProps {
                            placeholder: "Search files and folders".to_owned(),
                            value: search_text,
                            masked: false,
                        })),
                )
                .child(ui_button(
                    ButtonVariant::Secondary,
                    ButtonSize::Medium,
                    false,
                    on_search,
                    text("Search"),
                ))
                .child(ui_button(
                    ButtonVariant::Secondary,
                    ButtonSize::Medium,
                    false,
                    {
                        let reload = reload.clone();
                        move || reload()
                    },
                    text("Refresh"),
                ))
                .child(ui_button(
                    ButtonVariant::Primary,
                    ButtonSize::Medium,
                    false,
                    on_upload,
                    text("Upload"),
                ))
                .child(
                    view()
                        .w(px(140.0))
                        .child(input(input::InputProps {
                            placeholder: "Folder name".to_owned(),
                            value: create_name,
                            masked: false,
                        })),
                )
                .child(ui_button(
                    ButtonVariant::Secondary,
                    ButtonSize::Medium,
                    false,
                    on_create_folder,
                    text("New folder"),
                ))
                .child(when(
                    move || moving_item.get().is_some(),
                    {
                        let complete_move = complete_move.clone();
                        move || {
                            ui_button(
                                ButtonVariant::Primary,
                                ButtonSize::Medium,
                                false,
                                {
                                    let complete_move = complete_move.clone();
                                    move || complete_move()
                                },
                                text("Move here"),
                            )
                        }
                    },
                )),
        )
        .child(
            view()
                .flex_1()
                .flex_col()
                .gap_3()
                .p_4()
                .child(when(
                    move || breadcrumb.get().len() > 1,
                    {
                        let go_to_folder = go_to_folder.clone();
                        let breadcrumb = breadcrumb;
                        move || {
                            let trail = breadcrumb.get();
                            let segments: Vec<BreadcrumbSegment> = trail
                                .iter()
                                .map(|frame| BreadcrumbSegment {
                                    label: frame.label.clone(),
                                })
                                .collect();
                            let go_to_folder = go_to_folder.clone();
                            let breadcrumb = breadcrumb;
                            let on_navigate = Rc::new(move |index: usize| {
                                let trail = breadcrumb.get();
                                if index >= trail.len() {
                                    return;
                                }
                                let next = trail[..=index].to_vec();
                                let target = next[index].clone();
                                go_to_folder(target.folder_id, next);
                            });
                            folder_breadcrumb(segments, on_navigate)
                        }
                    },
                ))
                .when_some(moving_item.get(), |this, (_node_id, name)| {
                    this.child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .p_3()
                            .rounded(move || nsh_base::theme().radius)
                            .bg(move || nsh_base::theme().card)
                            .border_1()
                            .border_color(move || nsh_base::theme().border)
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
                                false,
                                move || moving_item.set(None),
                                text("Cancel"),
                            )),
                    )
                })
                .child(when(
                    move || search_results.get().is_some(),
                    move || {
                        text("Search results")
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || nsh_base::theme().muted_foreground)
                    },
                ))
                .when_some(pending_rename.get(), |this, target| {
                    this.child(rename_bar(
                        target.name,
                        rename_input,
                        confirm_rename.clone(),
                        Rc::new(move || pending_rename.set(None)),
                    ))
                })
                .when_some(pending_delete.get(), |this, target| {
                    this.child(delete_confirm_bar(
                        target.name.clone(),
                        {
                            let perform_delete = perform_delete.clone();
                            let node_id = target.node_id;
                            Rc::new(move || perform_delete(node_id))
                        },
                        Rc::new(move || pending_delete.set(None)),
                    ))
                })
                .when_some(loading.get().then_some(()), |this, _| {
                    this.child(
                        text("Loading…")
                            .text_sm()
                            .text_color(move || nsh_base::theme().muted_foreground),
                    )
                })
                .when_some(local_error.get(), |this, message| this.child(error_banner(message)))
                .child({
                    let go_to_folder = go_to_folder.clone();
                    let breadcrumb = breadcrumb;
                    let pending_delete = pending_delete;
                    let pending_rename = pending_rename;
                    let rename_input = rename_input;
                    let start_download = start_download.clone();
                    let moving_item = moving_item;
                    let search_results = search_results;
                    view().flex_1().flex_col().gap_1().child(each(
                        displayed_entries,
                        |entry| entry.node_id,
                        move |entry, _index| {
                            let summary = entry.get();
                            let go_to_folder = go_to_folder.clone();
                            let breadcrumb = breadcrumb;
                            let pending_delete = pending_delete;
                            let pending_rename = pending_rename;
                            let rename_input = rename_input;
                            let start_download = start_download.clone();
                            let on_open_folder = if summary.kind == NodeKind::Folder {
                                let summary = summary.clone();
                                let search_results = search_results;
                                Some(Rc::new(move || {
                                    let summary = summary.clone();
                                    search_results.set(None);
                                    let mut trail = breadcrumb.get();
                                    trail.push(BrowseFrame {
                                        folder_id: summary.node_id,
                                        label: summary.name.clone(),
                                    });
                                    go_to_folder(summary.node_id, trail);
                                }) as Rc<dyn Fn()>)
                            } else {
                                None
                            };
                            let summary_for_select = summary.clone();
                            let summary_for_menu = summary.clone();
                            let on_select = Rc::new(move |action: FileRowAction| {
                                let summary = summary_for_select.clone();
                                match action {
                                    FileRowAction::Download => start_download(summary),
                                    FileRowAction::Rename => {
                                        rename_input.set(summary.name.clone());
                                        pending_rename.set(Some(PendingRename {
                                            node_id: summary.node_id,
                                            name: summary.name.clone(),
                                        }));
                                    }
                                    FileRowAction::Delete => {
                                        pending_delete.set(Some(PendingDelete {
                                            node_id: summary.node_id,
                                            name: summary.name.clone(),
                                        }));
                                    }
                                    FileRowAction::Move => {
                                        moving_item.set(Some((
                                            summary.node_id,
                                            summary.name.clone(),
                                        )));
                                    }
                                }
                            });
                            let menu_items = Rc::new(move || {
                                actions_for_entry(&summary_for_menu, on_select.clone())
                            });
                            file_row(FileRowProps {
                                summary,
                                menu_items,
                                on_open_folder,
                            })
                        },
                    ))
                }),
        )
}

fn rename_bar(
    original: String,
    rename_input: Signal<String>,
    on_confirm: Rc<dyn Fn()>,
    on_cancel: Rc<dyn Fn()>,
) -> impl IntoElement {
    view()
        .flex_col()
        .gap_2()
        .p_3()
        .rounded(move || nsh_base::theme().radius)
        .bg(move || nsh_base::theme().card)
        .border_1()
        .border_color(move || nsh_base::theme().border)
        .child(
            text(format!("Rename “{original}”"))
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(input(input::InputProps {
                    placeholder: "New name".to_owned(),
                    value: rename_input,
                    masked: false,
                }))
                .child(ui_button(
                    ButtonVariant::Primary,
                    ButtonSize::Medium,
                    false,
                    {
                        let on_confirm = on_confirm.clone();
                        move || on_confirm()
                    },
                    text("Save"),
                ))
                .child(ui_button(
                    ButtonVariant::Secondary,
                    ButtonSize::Medium,
                    false,
                    {
                        let on_cancel = on_cancel.clone();
                        move || on_cancel()
                    },
                    text("Cancel"),
                )),
        )
}

fn delete_confirm_bar(
    name: String,
    on_confirm: Rc<dyn Fn()>,
    on_cancel: Rc<dyn Fn()>,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .p_3()
        .rounded(move || nsh_base::theme().radius)
        .bg(move || nsh_base::theme().destructive.opacity(0.08))
        .border_1()
        .border_color(move || nsh_base::theme().destructive.opacity(0.35))
        .child(
            text(format!("Delete “{name}”?"))
                .text_sm()
                .flex_1()
                .text_color(move || nsh_base::theme().foreground),
        )
        .child(ui_button(
            ButtonVariant::Destructive,
            ButtonSize::Medium,
            false,
            {
                let on_confirm = on_confirm.clone();
                move || on_confirm()
            },
            text("Delete"),
        ))
        .child(ui_button(
            ButtonVariant::Secondary,
            ButtonSize::Medium,
            false,
            {
                let on_cancel = on_cancel.clone();
                move || on_cancel()
            },
            text("Cancel"),
        ))
}