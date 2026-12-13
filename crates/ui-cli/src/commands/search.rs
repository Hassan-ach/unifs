use crate::backend;
use crate::commands::require_unlocked_vault;
use protocol::CoreHandle;
use protocol::QueryResult;
use std::time::Duration;

/// Search for files matching text.
pub fn handle(core: &CoreHandle, text: &str, limit: Option<u32>) -> Result<(), String> {
    require_unlocked_vault(core)?;
    let handle =
        backend::query_search(core, text.to_owned(), limit).map_err(|e| e.code().to_owned())?;
    let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10)) else {
        return Err("search query timed out. Make sure the vault is unlocked (run 'unifs-cli session-state' to check).".to_owned());
    };
    print_query_result(result)?;
    Ok(())
}

fn print_query_result(result: QueryResult) -> Result<(), String> {
    match result {
        QueryResult::SearchResults(results) => {
            println!("search: text=\"{}\"", results.text);
            println!("  matches={}", results.matches.len());
            for entry in &results.matches {
                println!("  id={} kind={:?} name={}", entry.node_id, entry.kind, entry.name);
            }
        }
        _ => {
            eprintln!("unifs: unexpected query result");
        }
    }
    Ok(())
}
