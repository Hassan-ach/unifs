use crate::backend;
use protocol::CoreHandle;
use protocol::QueryResult;
use std::time::Duration;

/// Get recovery key status.
pub fn handle(core: &CoreHandle) -> Result<(), String> {
    let handle = backend::query_recovery_status(core).map_err(|e| e.code().to_owned())?;
    let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10)) else {
        return Err("recovery-status query timed out".to_owned());
    };
    print_query_result(result)?;
    Ok(())
}

fn print_query_result(result: QueryResult) -> Result<(), String> {
    match result {
        QueryResult::RecoveryStatus(status) => {
            println!("recovery-status:");
            println!("  copies_present={}", status.copies_present);
            println!("  copies_total={}", status.copies_total);
            println!("  acknowledged={}", status.acknowledged);
        }
        _ => {
            eprintln!("unifs: unexpected query result");
        }
    }
    Ok(())
}
