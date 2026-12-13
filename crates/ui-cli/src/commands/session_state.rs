use crate::backend;
use protocol::CoreHandle;
use protocol::QueryResult;
use std::time::Duration;

/// Query the current vault/session state.
pub fn handle(core: &CoreHandle) -> Result<(), String> {
    let handle = backend::query_session_state(core).map_err(|e| e.code().to_owned())?;
    let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10)) else {
        return Err("session-state query timed out".to_owned());
    };
    print_query_result(result)?;
    Ok(())
}

fn print_query_result(result: QueryResult) -> Result<(), String> {
    match result {
        QueryResult::SessionState(report) => {
            println!("session-state: {:?}", report.state);
        }
        _ => {
            eprintln!("unifs: unexpected query result");
        }
    }
    Ok(())
}
