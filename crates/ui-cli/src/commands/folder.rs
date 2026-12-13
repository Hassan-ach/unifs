use crate::backend;
use crate::commands::require_unlocked_vault;
use crate::commands::resolve::{resolve_folder, root_node_id};
use protocol::CoreHandle;
use protocol::QueryResult;
use std::time::Duration;

/// List the contents of a folder.
/// Omits the name to list the root folder.
pub fn handle(core: &CoreHandle, name: Option<&str>) -> Result<(), String> {
    require_unlocked_vault(core)?;
    let parent_id = match name {
        Some(name) => resolve_folder(core, root_node_id(), name)?,
        None => root_node_id(),
    };
    let handle = backend::query_folder(core, parent_id).map_err(|e| e.code().to_owned())?;
    let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10)) else {
        return Err("folder query timed out. Make sure the vault is unlocked (run 'unifs-cli session-state' to check).".to_owned());
    };
    print_folder_listing(result, name.unwrap_or("root"))?;
    Ok(())
}

fn print_folder_listing(result: QueryResult, label: &str) -> Result<(), String> {
    match result {
        QueryResult::FolderListing(listing) => {
            println!("{}/", label);
            if listing.entries.is_empty() {
                println!("  (empty)");
            } else {
                for entry in &listing.entries {
                    match entry.kind {
                        types::NodeKind::Folder => {
                            println!("  {}/", entry.name);
                        }
                        types::NodeKind::File => {
                            let size = entry
                                .size_bytes
                                .map(|s| format!(" {} bytes", s))
                                .unwrap_or_default();
                            println!("  {}{}", entry.name, size);
                        }
                    }
                }
            }
        }
        _ => {
            eprintln!("unifs: unexpected query result");
        }
    }
    Ok(())
}
