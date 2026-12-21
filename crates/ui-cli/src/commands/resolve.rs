use crate::backend;
use protocol::{CoreHandle, QueryResult};
use std::time::Duration;
use types::{AccountId, NodeId, NodeKind};
use uuid::Uuid;

const VAULT_PATH_HINT: &str =
    "Paths are relative to the vault root, not the current directory. Run 'unifs-cli folder list' to browse.";

pub(crate) fn root_node_id() -> NodeId {
    NodeId::from_uuid(Uuid::nil())
}

fn missing_path(kind: &str, path: &str) -> String {
    format!("{kind} '{path}' does not exist in the vault\n{VAULT_PATH_HINT}")
}

fn kind_label(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::File => "file",
        NodeKind::Folder => "folder",
    }
}

fn mismatch_message(name: &str, kind: NodeKind) -> String {
    match kind {
        NodeKind::File => format!("'{name}' is a folder, not a file"),
        NodeKind::Folder => format!("'{name}' is a file, not a folder"),
    }
}

fn find_node_by_name(
    core: &CoreHandle,
    parent_id: NodeId,
    name: &str,
    kind: Option<NodeKind>,
) -> Result<Option<NodeId>, String> {
    let handle = backend::query_folder(core, parent_id).map_err(|e| e.to_string())?;
    let result = backend::wait_for_query_result(&handle, Duration::from_secs(10))
        .map_err(|failure| failure.describe("folder lookup timed out"))?;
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

fn leaf_name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

fn resolve_kind(
    core: &CoreHandle,
    parent_id: NodeId,
    path: &str,
    kind: NodeKind,
) -> Result<NodeId, String> {
    let name = leaf_name(path);
    match find_node_by_name(core, parent_id, name, Some(kind))? {
        Some(id) => Ok(id),
        None => match find_node_by_name(core, parent_id, name, None)? {
            Some(_) => Err(mismatch_message(name, kind)),
            None => Err(missing_path(kind_label(kind), path)),
        },
    }
}

fn resolve_any(core: &CoreHandle, parent_id: NodeId, path: &str) -> Result<NodeId, String> {
    let name = leaf_name(path);
    match find_node_by_name(core, parent_id, name, None)? {
        Some(id) => Ok(id),
        None => Err(missing_path("node", path)),
    }
}

pub(crate) fn resolve_folder(
    core: &CoreHandle,
    parent_id: NodeId,
    path: &str,
) -> Result<NodeId, String> {
    resolve_kind(core, parent_id, path, NodeKind::Folder)
}

pub(crate) fn resolve_file(
    core: &CoreHandle,
    parent_id: NodeId,
    path: &str,
) -> Result<NodeId, String> {
    resolve_kind(core, parent_id, path, NodeKind::File)
}

pub(crate) fn resolve_node(
    core: &CoreHandle,
    parent_id: NodeId,
    path: &str,
) -> Result<NodeId, String> {
    resolve_any(core, parent_id, path)
}

fn parse_path(input: &str) -> Result<Vec<&str>, String> {
    let invalid = input.is_empty()
        || input.starts_with('/')
        || input.ends_with('/')
        || input.split('/').any(|segment| segment.is_empty() || segment == "." || segment == "..");
    if invalid {
        return Err(format!("invalid path '{input}'"));
    }
    Ok(input.split('/').collect())
}

fn resolve_parent(core: &CoreHandle, path: &str) -> Result<NodeId, String> {
    let segments = parse_path(path)?;
    let Some((_, parents)) = segments.split_last() else {
        return Err(format!("invalid path '{path}'"));
    };
    let parent_path: Vec<String> = parents.iter().map(|segment| (*segment).to_owned()).collect();
    resolve_path(core, &parent_path).map_err(|error| {
        format!(
            "cannot resolve parent path '{}' of '{path}': {error}\n{VAULT_PATH_HINT}",
            parent_path.join("/")
        )
    })
}

pub(crate) fn resolve_file_path(core: &CoreHandle, path: &str) -> Result<NodeId, String> {
    let parent_id = resolve_parent(core, path)?;
    resolve_file(core, parent_id, path)
}

pub(crate) fn resolve_folder_path(core: &CoreHandle, path: &str) -> Result<NodeId, String> {
    let parent_id = resolve_parent(core, path)?;
    resolve_folder(core, parent_id, path)
}

pub(crate) fn resolve_node_path(core: &CoreHandle, path: &str) -> Result<NodeId, String> {
    let parent_id = resolve_parent(core, path)?;
    resolve_node(core, parent_id, path)
}

pub(crate) fn resolve_account(core: &CoreHandle, identifier: &str) -> Result<AccountId, String> {
    let handle = backend::query_accounts(core).map_err(|e| e.to_string())?;
    let result = backend::wait_for_query_result(&handle, Duration::from_secs(10))
        .map_err(|failure| failure.describe("account lookup timed out"))?;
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

pub(crate) fn resolve_path(core: &CoreHandle, path: &[String]) -> Result<NodeId, String> {
    if path.is_empty() {
        return Ok(root_node_id());
    }
    let handle = backend::query_resolve_path(core, path.to_vec()).map_err(|e| e.to_string())?;
    let result = backend::wait_for_query_result(&handle, Duration::from_secs(10))
        .map_err(|failure| failure.describe("path resolution timed out"))?;
    match result {
        QueryResult::ResolvedPath(resolved) => Ok(resolved.node_id),
        _ => Err("unexpected query result while resolving path".to_owned()),
    }
}

pub fn handle_resolve_path(core: &CoreHandle, path: Vec<String>) -> Result<(), String> {
    let node_id = resolve_path(core, &path)?;
    println!("node_id: {}", node_id);
    Ok(())
}
