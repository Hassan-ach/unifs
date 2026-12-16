use std::cell::Cell;
use std::rc::Rc;

use nsh_core::prelude::*;
use protocol::NodeSummary;
use types::NodeId;

use crate::services::protocol_ui::vault_root_id;

#[derive(Clone, PartialEq, Eq)]
pub struct BrowseFrame {
    pub folder_id: NodeId,
    pub label: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct PendingDelete {
    pub node_id: NodeId,
    pub name: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct PendingRename {
    pub node_id: NodeId,
    pub name: String,
}

#[derive(Clone)]
pub struct BrowserSignals {
    pub current_folder: Signal<NodeId>,
    pub breadcrumb: Signal<Vec<BrowseFrame>>,
    pub entries: Signal<Vec<NodeSummary>>,
    pub local_error: Signal<Option<String>>,
    pub create_name: Signal<String>,
    pub folder_dialog_open: Signal<bool>,
    pub loading: Signal<bool>,
    pub searching: Signal<bool>,
    pub pending_delete: Signal<Option<PendingDelete>>,
    pub pending_rename: Signal<Option<PendingRename>>,
    pub rename_input: Signal<String>,
    pub search_text: Signal<String>,
    pub search_results: Signal<Option<Vec<NodeSummary>>>,
    pub moving_item: Signal<Option<(NodeId, String)>>,
    pub search_generation: Rc<Cell<u64>>,
}

impl BrowserSignals {
    pub fn new() -> Self {
        Self {
            current_folder: signal(vault_root_id()),
            breadcrumb: signal(vec![BrowseFrame {
                folder_id: vault_root_id(),
                label: "Vault".to_owned(),
            }]),
            entries: signal(Vec::new()),
            local_error: signal(None::<String>),
            create_name: signal(String::new()),
            folder_dialog_open: signal(false),
            loading: signal(false),
            searching: signal(false),
            pending_delete: signal(None::<PendingDelete>),
            pending_rename: signal(None::<PendingRename>),
            rename_input: signal(String::new()),
            search_text: signal(String::new()),
            search_results: signal(None::<Vec<NodeSummary>>),
            moving_item: signal(None::<(NodeId, String)>),
            search_generation: Rc::new(Cell::new(0u64)),
        }
    }
}
