use std::time::Duration;

use nsh_core::file_dialog::{OpenDialog, SaveDialog};
use nsh_core::prelude::*;
use protocol::{Command, NodeSummary, Query, QueryResult};
use types::{NodeId, NodeKind};

use crate::services::daemon_command::run_command;
use crate::services::protocol_ui::run_query;
use crate::state::AppState;

use super::signals::{BrowseFrame, BrowserSignals};

impl BrowserSignals {
    pub fn mount_effects(&self, state: &AppState) {
        self.mount_load_effect(state);
        self.mount_search_effect(state);
    }

    fn mount_load_effect(&self, state: &AppState) {
        let state = state.clone();
        let browser = self.clone();
        effect(move || {
            if !state.connection_status().get().is_connected() {
                browser.entries.set(Vec::new());
                return;
            }
            let _ = state.session_epoch().get();
            let _ = state.listing_epoch().get();
            let _ = browser.current_folder.get();
            browser.load_folder(&state);
        });
    }

    fn mount_search_effect(&self, state: &AppState) {
        let state = state.clone();
        let browser = self.clone();
        effect(move || {
            let query = browser.search_text.get().trim().to_owned();
            let token = browser.search_generation.get() + 1;
            browser.search_generation.set(token);
            if query.is_empty() {
                browser.search_results.set(None);
                browser.searching.set(false);
                return;
            }
            let browser = browser.clone();
            let state = state.clone();
            spawn(async move {
                tokio::time::sleep(Duration::from_millis(220)).await;
                if browser.search_generation.get() != token {
                    return;
                }
                browser.run_search(&state, query, token);
            });
        });
    }

    pub fn load_folder(&self, state: &AppState) {
        let parent_id = self.current_folder.get();
        let client = state.daemon_client();
        let browser = self.clone();
        browser.loading.set(true);
        browser.local_error.set(None);
        spawn(async move {
            let result = run_query(&client, Query::ListFolder { parent_id }, |reply| match reply {
                QueryResult::FolderListing(listing) => Ok(listing.entries),
                _ => Err("unexpected folder listing reply".to_owned()),
            })
            .await;
            browser.loading.set(false);
            match result {
                Ok(list) => browser.entries.set(list),
                Err(message) => browser.local_error.set(Some(message)),
            }
        });
    }

    fn run_search(&self, state: &AppState, text: String, token: u64) {
        if text.is_empty() {
            self.search_results.set(None);
            self.searching.set(false);
            return;
        }
        let client = state.daemon_client();
        let browser = self.clone();
        browser.searching.set(true);
        browser.local_error.set(None);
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
            if browser.search_generation.get() != token {
                return;
            }
            browser.searching.set(false);
            match result {
                Ok(matches) => browser.search_results.set(Some(matches)),
                Err(message) => browser.local_error.set(Some(message)),
            }
        });
    }

    pub fn go_to_folder(&self, folder_id: NodeId, trail: Vec<BrowseFrame>) {
        self.current_folder.set(folder_id);
        self.breadcrumb.set(trail);
        self.pending_delete.set(None);
        self.pending_rename.set(None);
        self.moving_item.set(None);
        self.search_text.set(String::new());
        self.search_results.set(None);
    }

    pub fn create_folder(&self, state: &AppState) {
        let name = self.create_name.get().trim().to_owned();
        self.local_error.set(None);
        if name.is_empty() {
            self.local_error.set(Some("Folder name cannot be empty".to_owned()));
            return;
        }
        let parent = self.current_folder.get();
        let client = state.daemon_client();
        let browser = self.clone();
        let state = state.clone();
        spawn(async move {
            match run_command(&client, Command::CreateFolder { parent_id: parent, name }).await {
                Ok(()) => {
                    browser.create_name.set(String::new());
                    browser.folder_dialog_open.set(false);
                    browser.load_folder(&state);
                }
                Err(message) => browser.local_error.set(Some(message)),
            }
        });
    }

    pub fn upload(&self, state: &AppState) {
        let parent = self.current_folder.get();
        let client = state.daemon_client();
        let browser = self.clone();
        let state = state.clone();
        spawn(async move {
            let picked = pick_paths(OpenDialog::files().multiple(true).title("Upload files")).await;
            let paths = match picked {
                Ok(Some(paths)) if !paths.is_empty() => paths,
                Ok(_) => return,
                Err(message) => {
                    browser.local_error.set(Some(message));
                    return;
                }
            };
            match run_command(
                &client,
                Command::UploadFiles { parent_id: parent, paths, encryption: None },
            )
            .await
            {
                Ok(()) => browser.load_folder(&state),
                Err(message) => browser.local_error.set(Some(message)),
            }
        });
    }

    pub fn delete_node(&self, state: &AppState, node_id: NodeId) {
        let client = state.daemon_client();
        let browser = self.clone();
        let state = state.clone();
        spawn(async move {
            match run_command(&client, Command::Delete { node_id }).await {
                Ok(()) => {
                    browser.pending_delete.set(None);
                    browser.load_folder(&state);
                }
                Err(message) => browser.local_error.set(Some(message)),
            }
        });
    }

    pub fn download(&self, state: &AppState, summary: NodeSummary) {
        if summary.kind != NodeKind::File {
            return;
        }
        let file_id = summary.node_id;
        let file_name = summary.name;
        let client = state.daemon_client();
        let browser = self.clone();
        spawn(async move {
            let destination =
                match pick_save_path(SaveDialog::new().file_name(file_name).title("Save file"))
                    .await
                {
                    Ok(Some(path)) => path,
                    Ok(None) => return,
                    Err(message) => {
                        browser.local_error.set(Some(message));
                        return;
                    }
                };
            if let Err(message) =
                run_command(&client, Command::DownloadFile { file_id, destination }).await
            {
                browser.local_error.set(Some(message));
            }
        });
    }

    pub fn confirm_rename(&self, state: &AppState) {
        let Some(target) = self.pending_rename.get() else {
            return;
        };
        let new_name = self.rename_input.get().trim().to_owned();
        if new_name.is_empty() {
            self.local_error.set(Some("Name cannot be empty".to_owned()));
            return;
        }
        let node_id = target.node_id;
        let client = state.daemon_client();
        let browser = self.clone();
        let state = state.clone();
        spawn(async move {
            match run_command(&client, Command::Rename { node_id, new_name }).await {
                Ok(()) => {
                    browser.pending_rename.set(None);
                    browser.rename_input.set(String::new());
                    browser.load_folder(&state);
                }
                Err(message) => browser.local_error.set(Some(message)),
            }
        });
    }

    pub fn complete_move(&self, state: &AppState) {
        let Some((node_id, _name)) = self.moving_item.get() else {
            return;
        };
        let new_parent_id = self.current_folder.get();
        let client = state.daemon_client();
        let browser = self.clone();
        let state = state.clone();
        spawn(async move {
            match run_command(&client, Command::Move { node_id, new_parent_id }).await {
                Ok(()) => {
                    browser.moving_item.set(None);
                    browser.load_folder(&state);
                }
                Err(message) => browser.local_error.set(Some(message)),
            }
        });
    }
}
