use crate::backend;
use crate::commands::require_unlocked_vault;
use protocol::CoreHandle;
use protocol::QueryResult;
use std::time::Duration;

pub fn handle(core: &CoreHandle) -> Result<(), String> {
    require_unlocked_vault(core)?;
    let handle = backend::query_operations(core).map_err(|e| e.to_string())?;
    let result = backend::wait_for_query_result(&handle, Duration::from_secs(10)).map_err(|failure| {
        failure.describe(
            "operations query timed out. Make sure the vault is unlocked (run 'unifs-cli session-state' to check).",
        )
    })?;
    print_query_result(result)?;
    Ok(())
}

fn print_query_result(result: QueryResult) -> Result<(), String> {
    match result {
        QueryResult::Operations(list) => {
            if list.operations.is_empty() {
                println!("(no operations)");
            } else {
                for op in &list.operations {
                    println!("id: {}", op.request_id);
                    println!("  kind: {:?}", op.kind);
                    println!("  state: {:?}", op.state);
                    println!(
                        "  progress: {}/{}",
                        op.progress.completed,
                        op.progress.total.unwrap_or(0)
                    );
                    println!();
                }
            }
        }
        _ => {
            eprintln!("unifs: unexpected query result");
        }
    }
    Ok(())
}
