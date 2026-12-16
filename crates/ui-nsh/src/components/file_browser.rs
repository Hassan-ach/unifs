use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use crate::ui::theme;
use nsh_core::file_dialog::{OpenDialog, SaveDialog};
use nsh_core::prelude::*;
use protocol::{Command, NodeSummary, Query, QueryResult};
use types::{NodeId, NodeKind};

use crate::services::daemon_command::run_command;
use crate::services::protocol_ui::{run_query, vault_root_id};
use crate::state::AppState;
use crate::ui::{
    actions_for_entry, button as ui_button, error_notice, file_row, input, input_submit,
    overlay_dialog, ButtonSize, ButtonVariant, FileRowAction, FileRowProps,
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
    let breadcrumb =
        signal(vec![BrowseFrame { folder_id: vault_root_id(), label: "Vault".to_owned() }]);
    let entries = signal(Vec::<NodeSummary>::new());
    let local_error = signal(None::<String>);
    let create_name = signal(String::new());
    let folder_dialog_open = signal(false);
    let loading = signal(false);
    let searching = signal(false);
    let pending_delete = signal(None::<PendingDelete>);
    let pending_rename = signal(None::<PendingRename>);
    let rename_input = signal(String::new());
    let search_text = signal(String::new());
    let search_results = signal(None::<Vec<NodeSummary>>);
    let moving_item = signal(None::<(NodeId, String)>);
    let search_generation = Rc::new(Cell::new(0u64));

    let load_folder: Rc<dyn Fn()> = {
        let state = state.clone();
        Rc::new(move || {
            let parent_id = current_folder.get();
            let client = state.daemon_client();
            loading.set(true);
            local_error.set(None);
            spawn(async move {
                let result =
                    run_query(&client, Query::ListFolder { parent_id }, |reply| match reply {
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

    let state_loader = state.clone();
    let load_folder_effect = load_folder.clone();
    effect(move || {
        if !state_loader.connection_status().get().is_connected() {
            entries.set(Vec::new());
            return;
        }
        let _ = state_loader.session_epoch().get();
        let _ = state_loader.listing_epoch().get();
        let _ = current_folder.get();
        load_folder_effect();
    });

    let go_to_folder = {
        Rc::new(move |folder_id: NodeId, trail: Vec<BrowseFrame>| {
            current_folder.set(folder_id);
            breadcrumb.set(trail);
            pending_delete.set(None);
            pending_rename.set(None);
            moving_item.set(None);
            search_text.set(String::new());
            search_results.set(None);
        })
    };

    let run_search: Rc<dyn Fn(String, u64)> = {
        let state = state.clone();
        let search_generation = search_generation.clone();
        Rc::new(move |text: String, token: u64| {
            if text.is_empty() {
                search_results.set(None);
                searching.set(false);
                return;
            }
            let client = state.daemon_client();
            let search_generation = search_generation.clone();
            searching.set(true);
            local_error.set(None);
            spawn(async move {
                let result = run_query(
                    &client,
                    Query::Search { text: text.clone(), limit: Some(100) },
                    |reply| match reply {
                        QueryResult::SearchResults(results) => Ok(results.matches),
                        _ => Err("unexpected search reply".to_owned()),
                    },
                )
                .await;
                if search_generation.get() != token {
                    return;
                }
                searching.set(false);
                match result {
                    Ok(matches) => search_results.set(Some(matches)),
                    Err(message) => local_error.set(Some(message)),
                }
            });
        })
    };

    let search_generation_effect = search_generation.clone();
    let run_search_effect = run_search.clone();
    effect(move || {
        let query = search_text.get().trim().to_owned();
        let token = search_generation_effect.get() + 1;
        search_generation_effect.set(token);
        if query.is_empty() {
            search_results.set(None);
            searching.set(false);
            return;
        }
        let run_search_effect = run_search_effect.clone();
        let search_generation_effect = search_generation_effect.clone();
        spawn(async move {
            tokio::time::sleep(Duration::from_millis(220)).await;
            if search_generation_effect.get() != token {
                return;
            }
            run_search_effect(query, token);
        });
    });

    let on_create_folder: Rc<dyn Fn()> = {
        let state = state.clone();
        let load_folder = load_folder.clone();
        Rc::new(move || {
            let name = create_name.get().trim().to_owned();
            local_error.set(None);
            if name.is_empty() {
                local_error.set(Some("Folder name cannot be empty".to_owned()));
                return;
            }
            let parent = current_folder.get();
            let client = state.daemon_client();
            let load_folder = load_folder.clone();
            spawn(async move {
                match run_command(&client, Command::CreateFolder { parent_id: parent, name }).await
                {
                    Ok(()) => {
                        create_name.set(String::new());
                        folder_dialog_open.set(false);
                        load_folder();
                    }
                    Err(message) => local_error.set(Some(message)),
                }
            });
        })
    };

    let on_upload = {
        let state = state.clone();
        let load_folder = load_folder.clone();
        move || {
            let parent = current_folder.get();
            let client = state.daemon_client();
            let load_folder = load_folder.clone();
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
                    Command::UploadFiles { parent_id: parent, paths, encryption: None },
                )
                .await
                {
                    Ok(()) => load_folder(),
                    Err(message) => local_error.set(Some(message)),
                }
            });
        }
    };

    let perform_delete = Rc::new({
        let state = state.clone();
        let load_folder = load_folder.clone();
        move |node_id: NodeId| {
            let client = state.daemon_client();
            let load_folder = load_folder.clone();
            spawn(async move {
                match run_command(&client, Command::Delete { node_id }).await {
                    Ok(()) => {
                        pending_delete.set(None);
                        load_folder();
                    }
                    Err(message) => local_error.set(Some(message)),
                }
            });
        }
    });

    let start_download = Rc::new({
        let state = state.clone();
        move |summary: NodeSummary| {
            if summary.kind != NodeKind::File {
                return;
            }
            let file_id = summary.node_id;
            let file_name = summary.name;
            let client = state.daemon_client();
            spawn(async move {
                let destination =
                    match pick_save_path(SaveDialog::new().file_name(file_name).title("Save file"))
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
        let load_folder = load_folder.clone();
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
            let load_folder = load_folder.clone();
            spawn(async move {
                match run_command(&client, Command::Rename { node_id, new_name }).await {
                    Ok(()) => {
                        pending_rename.set(None);
                        rename_input.set(String::new());
                        load_folder();
                    }
                    Err(message) => local_error.set(Some(message)),
                }
            });
        })
    };

    let complete_move: Rc<dyn Fn()> = {
        let state = state.clone();
        let load_folder = load_folder.clone();
        Rc::new(move || {
            let Some((node_id, _name)) = moving_item.get() else {
                return;
            };
            let new_parent_id = current_folder.get();
            let client = state.daemon_client();
            let load_folder = load_folder.clone();
            spawn(async move {
                match run_command(&client, Command::Move { node_id, new_parent_id }).await {
                    Ok(()) => {
                        moving_item.set(None);
                        load_folder();
                    }
                    Err(message) => local_error.set(Some(message)),
                }
            });
        })
    };

    view()
        .flex_1()
        .flex_col()
        .min_h(px(0.0))
        .bg(move || theme().background)
        .child(toolbar(
            search_text,
            folder_dialog_open,
            on_upload,
            moving_item,
            complete_move.clone(),
        ))
        .child(when(move || folder_dialog_open.get(), {
            let on_create_folder = on_create_folder.clone();
            move || {
                new_folder_dialog(
                    create_name,
                    {
                        let on_create_folder = on_create_folder.clone();
                        move || on_create_folder()
                    },
                    Rc::new(move || folder_dialog_open.set(false)),
                )
            }
        }))
        .child(
            view()
                .flex_1()
                .flex_col()
                .min_h(px(0.0))
                .gap_3()
                .p_4()
                .child(path_row(breadcrumb, go_to_folder.clone()))
                .child(when(
                    move || moving_item.get().is_some(),
                    move || {
                        let name = moving_item.get().map(|(_, name)| name).unwrap_or_default();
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
                                move || moving_item.set(None),
                                text("Cancel"),
                            ))
                    },
                ))
                .child(when(
                    move || search_results.get().is_some(),
                    move || {
                        let count = search_results.get().map(|rows| rows.len()).unwrap_or(0);
                        text(format!("Search results ({count})"))
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().muted_foreground)
                    },
                ))
                .child(when(move || pending_rename.get().is_some(), {
                    let confirm_rename = confirm_rename.clone();
                    move || {
                        let original =
                            pending_rename.get().map(|target| target.name).unwrap_or_default();
                        rename_bar(
                            original,
                            rename_input,
                            confirm_rename.clone(),
                            Rc::new(move || pending_rename.set(None)),
                        )
                    }
                }))
                .child(when(move || pending_delete.get().is_some(), {
                    let perform_delete = perform_delete.clone();
                    move || {
                        let target = pending_delete.get();
                        let name =
                            target.as_ref().map(|item| item.name.clone()).unwrap_or_default();
                        let node_id = target.map(|item| item.node_id);
                        delete_confirm_bar(
                            name,
                            Rc::new({
                                let perform_delete = perform_delete.clone();
                                move || {
                                    if let Some(node_id) = node_id {
                                        perform_delete(node_id);
                                    }
                                }
                            }),
                            Rc::new(move || pending_delete.set(None)),
                        )
                    }
                }))
                .child(when(
                    move || loading.get() || searching.get(),
                    || text("Loading…").text_sm().text_color(move || theme().muted_foreground),
                ))
                .child(error_notice(local_error))
                .child(when(
                    move || {
                        !loading.get()
                            && !searching.get()
                            && search_results.get().map(|rows| rows.is_empty()).unwrap_or(false)
                    },
                    || {
                        text("No matching files or folders.")
                            .text_sm()
                            .text_color(move || theme().muted_foreground)
                    },
                ))
                .child(when(
                    move || {
                        !loading.get() && search_results.get().is_none() && entries.get().is_empty()
                    },
                    || {
                        text("This folder is empty.")
                            .text_sm()
                            .text_color(move || theme().muted_foreground)
                    },
                ))
                .child(entry_list(
                    entries,
                    search_results,
                    breadcrumb,
                    go_to_folder,
                    pending_delete,
                    pending_rename,
                    rename_input,
                    start_download,
                    moving_item,
                )),
        )
}

fn toolbar(
    search_text: Signal<String>,
    folder_dialog_open: Signal<bool>,
    on_upload: impl Fn() + 'static,
    moving_item: Signal<Option<(NodeId, String)>>,
    complete_move: Rc<dyn Fn()>,
) -> impl IntoElement {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .p_4()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(move || theme().border)
        .child(view().flex_1().min_w(px(160.0)).child(input(input::InputProps {
            placeholder: "Search files and folders".to_owned(),
            value: search_text,
            masked: false,
        })))
        .child(ui_button(
            ButtonVariant::Primary,
            ButtonSize::Medium,
            || false,
            on_upload,
            text("Upload"),
        ))
        .child(ui_button(
            ButtonVariant::Secondary,
            ButtonSize::Medium,
            || false,
            move || folder_dialog_open.set(true),
            text("New folder"),
        ))
        .child(when(
            move || moving_item.get().is_some(),
            move || {
                ui_button(
                    ButtonVariant::Primary,
                    ButtonSize::Medium,
                    || false,
                    {
                        let complete_move = complete_move.clone();
                        move || complete_move()
                    },
                    text("Move here"),
                )
            },
        ))
}

fn new_folder_dialog(
    create_name: Signal<String>,
    on_create: impl Fn() + 'static,
    on_cancel: Rc<dyn Fn()>,
) -> impl IntoElement {
    let on_create = Rc::new(on_create);
    overlay_dialog(
        "New folder",
        "Choose a name for the folder in this location.",
        {
            let on_cancel = on_cancel.clone();
            move || on_cancel()
        },
        view()
            .flex_col()
            .gap_3()
            .child(input_submit(
                input::InputProps {
                    placeholder: "Folder name".to_owned(),
                    value: create_name,
                    masked: false,
                },
                {
                    let on_create = on_create.clone();
                    move || on_create()
                },
            ))
            .child(
                view()
                    .flex_row()
                    .gap_2()
                    .child(ui_button(
                        ButtonVariant::Primary,
                        ButtonSize::Medium,
                        || false,
                        {
                            let on_create = on_create.clone();
                            move || on_create()
                        },
                        text("Create"),
                    ))
                    .child(ui_button(
                        ButtonVariant::Secondary,
                        ButtonSize::Medium,
                        || false,
                        {
                            let on_cancel = on_cancel.clone();
                            move || on_cancel()
                        },
                        text("Cancel"),
                    )),
            ),
    )
}

fn path_row(
    breadcrumb: Signal<Vec<BrowseFrame>>,
    go_to_folder: Rc<dyn Fn(NodeId, Vec<BrowseFrame>)>,
) -> impl IntoElement {
    when(
        move || breadcrumb.get().len() > 1,
        move || {
            view().flex_row().flex_wrap().items_center().gap_1().child(each(
                move || breadcrumb.get(),
                |frame| frame.folder_id,
                {
                    let go_to_folder = go_to_folder.clone();
                    let breadcrumb = breadcrumb;
                    move |frame: ReadSignal<BrowseFrame>, index| {
                        let label = frame.get().label.clone();
                        let is_last = {
                            let breadcrumb = breadcrumb;
                            move || index.get() + 1 == breadcrumb.get().len()
                        };
                        view()
                            .flex_row()
                            .items_center()
                            .gap_1()
                            .child(when(
                                move || index.get() > 0,
                                || text("/").text_sm().text_color(move || theme().muted_foreground),
                            ))
                            .child(when(is_last, {
                                let label = label.clone();
                                move || {
                                    text(label.clone()).text_sm().font_weight(FontWeight::SEMIBOLD)
                                }
                            }))
                            .child(when(move || !is_last(), {
                                let go_to_folder = go_to_folder.clone();
                                let breadcrumb = breadcrumb;
                                let label = label.clone();
                                move || {
                                    let index = index.get();
                                    ui_button(
                                        ButtonVariant::Secondary,
                                        ButtonSize::Small,
                                        || false,
                                        {
                                            let go_to_folder = go_to_folder.clone();
                                            let breadcrumb = breadcrumb;
                                            move || {
                                                let trail = breadcrumb.get();
                                                let Some(next) =
                                                    trail.get(..=index).map(<[_]>::to_vec)
                                                else {
                                                    return;
                                                };
                                                let Some(target) = next.get(index).cloned() else {
                                                    return;
                                                };
                                                go_to_folder(target.folder_id, next);
                                            }
                                        },
                                        text(label.clone()).text_sm(),
                                    )
                                }
                            }))
                    }
                },
            ))
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn entry_list(
    entries: Signal<Vec<NodeSummary>>,
    search_results: Signal<Option<Vec<NodeSummary>>>,
    breadcrumb: Signal<Vec<BrowseFrame>>,
    go_to_folder: Rc<dyn Fn(NodeId, Vec<BrowseFrame>)>,
    pending_delete: Signal<Option<PendingDelete>>,
    pending_rename: Signal<Option<PendingRename>>,
    rename_input: Signal<String>,
    start_download: Rc<dyn Fn(NodeSummary)>,
    moving_item: Signal<Option<(NodeId, String)>>,
) -> impl IntoElement {
    scroll().flex_1().child(view().flex_col().gap_1().child(each(
        move || search_results.get().unwrap_or_else(|| entries.get()),
        |entry| entry.node_id,
        move |entry, _index| {
            let summary = entry.get();
            let on_open_folder = if summary.kind == NodeKind::Folder {
                let summary = summary.clone();
                let search_results = search_results;
                let go_to_folder = go_to_folder.clone();
                Some(Rc::new(move || {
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
            let start_download = start_download.clone();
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
                        moving_item.set(Some((summary.node_id, summary.name.clone())));
                    }
                }
            });
            let menu_items =
                Rc::new(move || actions_for_entry(&summary_for_menu, on_select.clone()));
            file_row(FileRowProps { summary, menu_items, on_open_folder })
        },
    )))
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
        .rounded(move || theme().radius)
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .child(text(format!("Rename “{original}”")).text_sm().font_weight(FontWeight::SEMIBOLD))
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(input_submit(
                    input::InputProps {
                        placeholder: "New name".to_owned(),
                        value: rename_input,
                        masked: false,
                    },
                    {
                        let on_confirm = on_confirm.clone();
                        move || on_confirm()
                    },
                ))
                .child(ui_button(
                    ButtonVariant::Primary,
                    ButtonSize::Medium,
                    || false,
                    {
                        let on_confirm = on_confirm.clone();
                        move || on_confirm()
                    },
                    text("Save"),
                ))
                .child(ui_button(
                    ButtonVariant::Secondary,
                    ButtonSize::Medium,
                    || false,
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
        .rounded(move || theme().radius)
        .bg(move || theme().destructive.opacity(0.08))
        .border_1()
        .border_color(move || theme().destructive.opacity(0.35))
        .child(
            text(format!("Delete “{name}”?"))
                .text_sm()
                .flex_1()
                .text_color(move || theme().foreground),
        )
        .child(ui_button(
            ButtonVariant::Destructive,
            ButtonSize::Medium,
            || false,
            {
                let on_confirm = on_confirm.clone();
                move || on_confirm()
            },
            text("Delete"),
        ))
        .child(ui_button(
            ButtonVariant::Secondary,
            ButtonSize::Medium,
            || false,
            {
                let on_cancel = on_cancel.clone();
                move || on_cancel()
            },
            text("Cancel"),
        ))
}
