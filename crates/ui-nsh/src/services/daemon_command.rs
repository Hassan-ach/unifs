use protocol::{Command, RequestEvent};

use crate::services::daemon::DaemonClient;
use crate::services::protocol_ui::{await_terminal_command, structured_error};

pub async fn run_command(client: &DaemonClient, command: Command) -> Result<(), String> {
    let handle = client
        .submit_command(command)
        .map_err(|error| format!("command failed: {error}"))?;
    match await_terminal_command(&handle).await? {
        RequestEvent::Completed(_) => Ok(()),
        RequestEvent::Failed(error) => Err(structured_error(&error).message()),
        _ => Err("unexpected command response".to_owned()),
    }
}