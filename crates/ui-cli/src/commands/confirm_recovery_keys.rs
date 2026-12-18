use std::time::Duration;

use protocol::{CommandResult, CoreHandle, RequestEvent};

use crate::backend;

pub fn handle(core: &CoreHandle) -> Result<(), String> {
    let handle = backend::submit_confirm_recovery_keys(core).map_err(|e| e.to_string())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(60)) else {
        return Err("confirm-recovery-keys timed out".to_owned());
    };
    match event {
        RequestEvent::Completed(CommandResult::RecoveryKeysConfirmed) => {
            println!("status: confirmed");
            Ok(())
        }
        RequestEvent::Completed(_) => Err("unexpected command result".to_owned()),
        RequestEvent::Failed(error) => Err(backend::format_command_error(&error)),
        _ => Err("unexpected command event".to_owned()),
    }
}
