use protocol::{Command, CommandResult, RequestEvent};

use crate::services::daemon::DaemonClient;
use crate::services::protocol_ui::{await_terminal_command, user_facing_error};

pub async fn run_command_result(
    client: &DaemonClient,
    command: Command,
) -> Result<CommandResult, String> {
    let handle =
        client.submit_command(command).map_err(|error| format!("command failed: {error}"))?;
    match await_terminal_command(&handle).await? {
        RequestEvent::Completed(result) => Ok(result),
        RequestEvent::Failed(error) => Err(user_facing_error(&error)),
        _ => Err("unexpected command response".to_owned()),
    }
}

pub async fn run_command(client: &DaemonClient, command: Command) -> Result<(), String> {
    run_command_result(client, command).await.map(|_| ())
}
