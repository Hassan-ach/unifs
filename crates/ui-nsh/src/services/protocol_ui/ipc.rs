use std::time::Duration;

use protocol::{CommandHandle, Query, QueryHandle, QueryReply, QueryResult, RequestEvent};

use super::errors::user_facing_error;
use crate::services::daemon::DaemonClient;

const IPC_POLL_INTERVAL: Duration = Duration::from_millis(10);
const IPC_TIMEOUT: Duration = Duration::from_secs(120);

pub async fn await_terminal_command(handle: &CommandHandle) -> Result<RequestEvent, String> {
    let deadline = tokio::time::Instant::now() + IPC_TIMEOUT;
    loop {
        match handle.try_next_event() {
            Ok(Some(event)) if event.is_terminal() => return Ok(event),
            Ok(Some(_)) | Ok(None) => {}
            Err(_) => return Err("command event stream closed".to_owned()),
        }
        if tokio::time::Instant::now() >= deadline {
            return Err("Timed out waiting for the daemon to finish this action.".to_owned());
        }
        tokio::time::sleep(IPC_POLL_INTERVAL).await;
    }
}

async fn await_query_reply(handle: &QueryHandle) -> Result<QueryReply, String> {
    let deadline = tokio::time::Instant::now() + IPC_TIMEOUT;
    loop {
        match handle.try_receive() {
            Ok(Some(reply)) => return Ok(reply),
            Ok(None) => {}
            Err(_) => return Err("query reply channel closed".to_owned()),
        }
        if tokio::time::Instant::now() >= deadline {
            return Err("Timed out waiting for a daemon reply.".to_owned());
        }
        tokio::time::sleep(IPC_POLL_INTERVAL).await;
    }
}

pub async fn fetch_session_report(
    client: &DaemonClient,
) -> Result<protocol::SessionStateReport, String> {
    let handle =
        client.query(Query::GetSessionState).map_err(|e| format!("session query failed: {e}"))?;
    match await_query_reply(&handle).await? {
        QueryReply::Ok(QueryResult::SessionState(report)) => Ok(report),
        QueryReply::Failed(error) => Err(user_facing_error(&error)),
        _ => Err("unexpected session state reply".to_owned()),
    }
}

pub async fn run_query<T, F>(client: &DaemonClient, query: Query, map: F) -> Result<T, String>
where
    F: FnOnce(QueryResult) -> Result<T, String>,
{
    let handle = client.query(query).map_err(|e| format!("query failed: {e}"))?;
    match await_query_reply(&handle).await? {
        QueryReply::Ok(result) => map(result),
        QueryReply::Failed(error) => Err(user_facing_error(&error)),
    }
}
