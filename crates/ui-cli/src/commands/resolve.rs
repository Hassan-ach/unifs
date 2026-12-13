use crate::backend;
use protocol::{CoreHandle, QueryResult};
use std::time::Duration;
use types::{AccountId, NodeId, NodeKind};
use uuid::Uuid;

/// NodeId of the root folder (the nil UUID), used as the default parent.
pub(crate) fn root_node_id() -> NodeId {
    NodeId::from_uuid(Uuid::nil())
}

/// Look up a node by name inside the given parent folder.
///
/// Returns `Ok(Some(node_id))` when exactly one entry matches, `Ok(None)` when
/// no entry matches, and `Err` when multiple entries share the name (ambiguous).
fn find_node_by_name(
    core: &CoreHandle,
    parent_id: NodeId,
    name: &str,
    kind: Option<NodeKind>,
) -> Result<Option<NodeId>, String> {
    let handle = backend::query_folder(core, parent_id).map_err(|e| e.code().to_owned())?;
    let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10)) else {
        return Err("folder lookup timed out".to_owned());
    };
    match result {
        QueryResult::FolderListing(listing) => {
            let mut matches: Vec<_> = listing
                .entries
                .into_iter()
                .filter(|entry| entry.name == name)
                .filter(|entry| kind.is_none_or(|wanted| entry.kind == wanted))
                .collect();
            match matches.len() {
                0 => Ok(None),
                1 => Ok(Some(matches.remove(0).node_id)),
                _ => Err(format!("ambiguous name '{name}': {} entries match", matches.len())),
            }
        }
        _ => Err("unexpected query result while looking up name".to_owned()),
    }
}

/// Resolve a folder name under `parent_id`. Errors when not found or ambiguous.
pub(crate) fn resolve_folder(
    core: &CoreHandle,
    parent_id: NodeId,
    name: &str,
) -> Result<NodeId, String> {
    match find_node_by_name(core, parent_id, name, Some(NodeKind::Folder))? {
        Some(id) => Ok(id),
        None => Err(format!("folder '{name}' does not exist")),
    }
}

/// Resolve a file name under `parent_id`. Errors when not found or ambiguous.
pub(crate) fn resolve_file(
    core: &CoreHandle,
    parent_id: NodeId,
    name: &str,
) -> Result<NodeId, String> {
    match find_node_by_name(core, parent_id, name, Some(NodeKind::File))? {
        Some(id) => Ok(id),
        None => Err(format!("file '{name}' does not exist")),
    }
}

/// Resolve any node name under `parent_id`. Errors when not found or ambiguous.
pub(crate) fn resolve_node(
    core: &CoreHandle,
    parent_id: NodeId,
    name: &str,
) -> Result<NodeId, String> {
    match find_node_by_name(core, parent_id, name, None)? {
        Some(id) => Ok(id),
        None => Err(format!("node '{name}' does not exist")),
    }
}

/// Resolve an account by its display identifier. Errors when not found or ambiguous.
pub(crate) fn resolve_account(core: &CoreHandle, identifier: &str) -> Result<AccountId, String> {
    let handle = backend::query_accounts(core).map_err(|e| e.code().to_owned())?;
    let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10)) else {
        return Err("account lookup timed out".to_owned());
    };
    match result {
        QueryResult::Accounts(list) => {
            let mut matches: Vec<_> = list
                .accounts
                .into_iter()
                .filter(|account| account.display_identifier == identifier)
                .collect();
            match matches.len() {
                0 => Err(format!("account '{identifier}' does not exist")),
                1 => Ok(matches.remove(0).account_id),
                _ => Err(format!(
                    "ambiguous account identifier '{identifier}': {} accounts match",
                    matches.len()
                )),
            }
        }
        _ => Err("unexpected query result while looking up account".to_owned()),
    }
}

/// Resolve a path like ["Photos", "notes.txt"] to a NodeId by traversing
/// folders from root. Errors when any segment doesn't exist.
pub(crate) fn resolve_path(core: &CoreHandle, path: &[String]) -> Result<NodeId, String> {
    if path.is_empty() {
        return Ok(root_node_id());
    }
    let handle =
        backend::query_resolve_path(core, path.to_vec()).map_err(|e| e.code().to_owned())?;
    let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10)) else {
        return Err("path resolution timed out".to_owned());
    };
    match result {
        QueryResult::ResolvedPath(resolved) => Ok(resolved.node_id),
        _ => Err("unexpected query result while resolving path".to_owned()),
    }
}

/// CLI handler for the `resolve-path` subcommand.
pub fn handle_resolve_path(core: &CoreHandle, path: Vec<String>) -> Result<(), String> {
    let node_id = resolve_path(core, &path)?;
    println!("node_id: {}", node_id);
    Ok(())
}
