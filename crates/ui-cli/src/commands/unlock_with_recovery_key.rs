use std::time::Duration;

use protocol::{CommandResult, CoreHandle, RequestEvent};

use crate::backend;
use crate::commands::print_recovery_keys;

pub fn handle(core: &CoreHandle, recovery_key: &str, new_password: &str) -> Result<(), String> {
    let handle = backend::submit_unlock_with_recovery_key(
        core,
        recovery_key.to_owned(),
        new_password.to_owned(),
    )
    .map_err(|e| e.to_string())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(180)) else {
        return Err("unlock-with-recovery-key timed out".to_owned());
    };
    match event {
        RequestEvent::Completed(CommandResult::VaultUnlocked { method, recovery_keys, .. }) => {
            println!("method: {method:?}");
            if let Some(keys) = recovery_keys {
                print_recovery_keys(&keys);
            }
            println!("status: unlocked");
            Ok(())
        }
        RequestEvent::Completed(_) => Err("unexpected command result".to_owned()),
        RequestEvent::Failed(error) => Err(backend::format_command_error(&error)),
        _ => Err("unexpected command event".to_owned()),
    }
}
