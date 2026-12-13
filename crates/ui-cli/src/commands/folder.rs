use crate::backend;
use protocol::CoreHandle;
use protocol::QueryResult;
use std::time::Duration;
use types::NodeId;
use uuid::Uuid;

/// List the contents of a folder.
/// Omits --parent-id to list the root folder.
pub fn handle(core: &CoreHandle, parent_id: Option<String>) -> Result<(), String> {
    let parent_id = match parent_id {
        Some(id) => id.parse::<NodeId>().map_err(|e| format!("invalid --parent-id: {e}"))?,
        None => NodeId::from_uuid(Uuid::nil()),
    };
    let handle = backend::query_folder(core, parent_id).map_err(|e| e.code().to_owned())?;
    let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10)) else {
        return Err("folder query timed out".to_owned());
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
