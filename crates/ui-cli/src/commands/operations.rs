use crate::backend;
use protocol::CoreHandle;
use protocol::QueryResult;
use std::time::Duration;

/// List in-progress and completed operations.
pub fn handle(core: &CoreHandle) -> Result<(), String> {
    let handle = backend::query_operations(core).map_err(|e| e.code().to_owned())?;
    let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10)) else {
        return Err("operations query timed out".to_owned());
    };
    print_query_result(result)?;
    Ok(())
}

fn print_query_result(result: QueryResult) -> Result<(), String> {
    match result {
        QueryResult::Operations(list) => {
            println!("operations:");
            if list.operations.is_empty() {
                println!("  (none)");
            } else {
                for op in &list.operations {
                    println!(
                        "  id={} kind={:?} state={:?} progress={:?}/{:?}",
                        op.request_id,
                        op.kind,
                        op.state,
                        op.progress.completed,
                        op.progress.total.unwrap_or(0),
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
