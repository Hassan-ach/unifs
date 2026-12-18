use crate::backend;
use crate::commands::require_unlocked_vault;
use protocol::CoreHandle;
use protocol::QueryResult;
use std::time::Duration;

pub fn handle(core: &CoreHandle) -> Result<(), String> {
    require_unlocked_vault(core)?;
    let handle = backend::query_storage_stats(core).map_err(|e| e.to_string())?;
    let result = backend::wait_for_query_result(&handle, Duration::from_secs(10)).map_err(|failure| {
        failure.describe(
            "storage stats query timed out. Make sure the vault is unlocked (run 'unifs-cli session state' to check).",
        )
    })?;
    print_query_result(result)?;
    Ok(())
}

fn print_query_result(result: QueryResult) -> Result<(), String> {
    match result {
        QueryResult::StorageStats(stats) => {
            println!("total_capacity_bytes: {}", stats.total_capacity_bytes);
            println!("used_capacity_bytes: {}", stats.used_capacity_bytes);
            println!("available_bytes: {}", stats.available_bytes);
            for (i, account) in stats.accounts.iter().enumerate() {
                println!("  account {}:", i + 1);
                println!("    used: {}", account.used_capacity_bytes);
                println!(
                    "    total: {}",
                    account
                        .total_capacity_bytes
                        .map_or_else(|| "unknown".to_owned(), |s| s.to_string())
                );
                println!("    reserved: {}", account.reserved_bytes);
            }
        }
        _ => {
            eprintln!("unifs: unexpected query result");
        }
    }
    Ok(())
}
