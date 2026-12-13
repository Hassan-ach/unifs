use crate::backend;
use protocol::CoreHandle;
use protocol::QueryResult;
use std::time::Duration;

/// Get storage statistics.
pub fn handle(core: &CoreHandle) -> Result<(), String> {
    let handle = backend::query_storage_stats(core).map_err(|e| e.code().to_owned())?;
    let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10)) else {
        return Err("storage-stats query timed out".to_owned());
    };
    print_query_result(result)?;
    Ok(())
}

fn print_query_result(result: QueryResult) -> Result<(), String> {
    match result {
        QueryResult::StorageStats(stats) => {
            println!("storage-stats:");
            println!("  total_capacity_bytes={}", stats.total_capacity_bytes);
            println!("  used_capacity_bytes={}", stats.used_capacity_bytes);
            println!("  available_bytes={}", stats.available_bytes);
            for account in &stats.accounts {
                println!(
                    "  account={} used={} total={:?} reserved={}",
                    account.account_id,
                    account.used_capacity_bytes,
                    account.total_capacity_bytes,
                    account.reserved_bytes,
                );
            }
        }
        _ => {
            eprintln!("unifs: unexpected query result");
        }
    }
    Ok(())
}
