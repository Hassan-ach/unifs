use crate::backend;
use protocol::CoreHandle;
use protocol::QueryResult;
use std::time::Duration;

/// Get current settings.
pub fn handle(core: &CoreHandle) -> Result<(), String> {
    let handle = backend::query_settings(core).map_err(|e| e.code().to_owned())?;
    let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10)) else {
        return Err("settings query timed out".to_owned());
    };
    print_query_result(result)?;
    Ok(())
}

fn print_query_result(result: QueryResult) -> Result<(), String> {
    match result {
        QueryResult::Settings(settings) => {
            println!("settings:");
            println!("  encryption_default={:?}", settings.encryption_default);
            println!("  password_at_launch={}", settings.password_at_launch);
        }
        _ => {
            eprintln!("unifs: unexpected query result");
        }
    }
    Ok(())
}
