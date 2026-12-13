use crate::backend;
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use std::time::Duration;
use types::AccountId;

/// Disconnect an account.
pub fn handle(core: &CoreHandle, account_id: &str) -> Result<(), String> {
    let account_id =
        account_id.parse::<AccountId>().map_err(|e| format!("invalid --account-id: {e}"))?;
    let handle =
        backend::submit_disconnect_account(core, account_id).map_err(|e| e.code().to_owned())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10)) else {
        return Err("disconnect-account timed out".to_owned());
    };
    print_command_result(event)?;
    Ok(())
}

fn print_command_result(event: RequestEvent) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::AccountDisconnected { account_id } => {
                println!("disconnect-account: ok id={account_id}");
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
