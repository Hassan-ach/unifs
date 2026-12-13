use crate::backend;
use crate::commands::require_unlocked_vault;
use crate::commands::resolve::resolve_account;
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use std::time::Duration;

/// Disconnect an account.
pub fn handle(core: &CoreHandle, identifier: &str) -> Result<(), String> {
    require_unlocked_vault(core)?;
    let account_id = resolve_account(core, identifier)?;
    let handle =
        backend::submit_disconnect_account(core, account_id).map_err(|e| e.code().to_owned())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10)) else {
        return Err("disconnect-account timed out".to_owned());
    };
    print_command_result(event, identifier)?;
    Ok(())
}

fn print_command_result(event: RequestEvent, identifier: &str) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::AccountDisconnected { account_id: _ } => {
                println!("identifier: {}", identifier);
                println!("status: disconnected");
            }
            _ => {
                eprintln!("unifs: unexpected command result");
            }
        },
        RequestEvent::Failed(error) => {
            return Err(format!("command failed: code={} kind={:?}", error.code, error.kind));
        }
        _ => {
            eprintln!("unifs: unexpected command event");
        }
    }
    Ok(())
}
