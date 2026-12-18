use std::time::Duration;

use protocol::{CommandResult, CoreHandle, RequestEvent};

use crate::backend;
use crate::commands::print_recovery_keys;

pub fn handle(core: &CoreHandle, password: &str) -> Result<(), String> {
    let handle = backend::submit_regenerate_recovery_keys(core, password.to_owned())
        .map_err(|e| e.to_string())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(180)) else {
        return Err("regenerate-recovery-keys timed out".to_owned());
    };
    match event {
        RequestEvent::Completed(CommandResult::RecoveryKeysRegenerated { keys }) => {
            print_recovery_keys(&keys);
            println!("status: regenerated");
            println!("After storing the keys, run: unifs-cli confirm-recovery-keys");
            Ok(())
        }
        RequestEvent::Completed(_) => Err("unexpected command result".to_owned()),
        RequestEvent::Failed(error) => Err(backend::format_command_error(&error)),
        _ => Err("unexpected command event".to_owned()),
    }
}
