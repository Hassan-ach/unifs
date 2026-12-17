use crate::backend;
use protocol::CoreHandle;
use protocol::QueryResult;
use std::time::Duration;

pub fn handle(core: &CoreHandle) -> Result<(), String> {
    let handle = backend::query_session_state(core).map_err(|e| e.to_string())?;
    let result = backend::wait_for_query_result(&handle, Duration::from_secs(10))
        .map_err(|failure| failure.describe("session-state query timed out"))?;
    print_query_result(result)?;
    Ok(())
}

fn print_query_result(result: QueryResult) -> Result<(), String> {
    match result {
        QueryResult::SessionState(report) => {
            println!("state: {:?}", report.state);
        }
        _ => {
            eprintln!("unifs: unexpected query result");
        }
    }
    Ok(())
}
