use crate::backend;
use crate::commands::require_unlocked_vault;
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use std::time::Duration;
use types::RequestId;

/// Cancel an in-progress operation.
pub fn handle(core: &CoreHandle, target_request_id: &str) -> Result<(), String> {
    require_unlocked_vault(core)?;
    let target_request_id = target_request_id
        .parse::<RequestId>()
        .map_err(|e| format!("invalid --target-request-id: {e}"))?;
    let handle = backend::submit_cancel_operation(core, target_request_id)
        .map_err(|e| e.code().to_owned())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10)) else {
        return Err(
            "cancel-operation timed out. Make sure the vault is unlocked (run 'unifs-cli session-state' to check)."
                .to_owned(),
        );
    };
    print_command_result(event)?;
    Ok(())
}

fn print_command_result(event: RequestEvent) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::OperationCancelled { target_request_id } => {
                println!("cancel-operation: ok target_request_id={target_request_id}");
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
