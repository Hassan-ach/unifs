use crate::backend;
use crate::commands::require_unlocked_vault;
use crate::commands::resolve::{resolve_file, root_node_id};
use protocol::CoreHandle;
use protocol::QueryResult;
use std::time::Duration;

/// Get file details.
pub fn handle(core: &CoreHandle, name: &str) -> Result<(), String> {
    require_unlocked_vault(core)?;
    let file_id = resolve_file(core, root_node_id(), name)?;
    let handle = backend::query_file(core, file_id).map_err(|e| e.code().to_owned())?;
    let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10)) else {
        return Err("file query timed out. Make sure the vault is unlocked (run 'unifs-cli session-state' to check).".to_owned());
    };
    print_query_result(result)?;
    Ok(())
}

fn print_query_result(result: QueryResult) -> Result<(), String> {
    match result {
        QueryResult::File(detail) => {
            println!("file: id={}", detail.node.node_id);
            println!("  name={}", detail.node.name);
            println!("  kind={:?}", detail.node.kind);
            println!("  size_bytes={:?}", detail.node.size_bytes);
            println!("  encryption={:?}", detail.node.encryption_mode);
            println!("  status={:?}", detail.node.status);
            println!("  mime_type={:?}", detail.mime_type);
        }
        _ => {
            eprintln!("unifs: unexpected query result");
        }
    }
    Ok(())
}
