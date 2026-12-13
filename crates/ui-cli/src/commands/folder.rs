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
    print_query_result(result)?;
    Ok(())
}

fn print_query_result(result: QueryResult) -> Result<(), String> {
    match result {
        QueryResult::FolderListing(listing) => {
            println!("folder: parent_id={}", listing.parent_id);
            if listing.entries.is_empty() {
                println!("  (empty)");
            } else {
                for entry in &listing.entries {
                    println!(
                        "  id={} kind={:?} name={} size={:?} encryption={:?} status={:?}",
                        entry.node_id,
                        entry.kind,
                        entry.name,
                        entry.size_bytes,
                        entry.encryption_mode,
                        entry.status,
                    );
                }
            }
        }
        _ => {
            eprintln!("unifs: unexpected query result");
        }
    }
    Ok(())
}
