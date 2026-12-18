use std::time::Duration;

use protocol::{CommandResult, CoreHandle, RequestEvent};

use crate::backend;
use crate::commands::print_recovery_keys;

pub fn handle(core: &CoreHandle, password: &str) -> Result<(), String> {
    let handle =
        backend::submit_rotate_vault_key(core, password.to_owned()).map_err(|e| e.to_string())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(180)) else {
        return Err("rotate-vault-key timed out".to_owned());
    };
    match event {
        RequestEvent::Completed(CommandResult::VaultKeyRotated {
            key_version,
            envelope_revision,
            recovery_keys,
        }) => {
            println!("key_version: {}", key_version.0);
            println!("envelope_revision: {}", envelope_revision.0);
            if let Some(keys) = recovery_keys {
                print_recovery_keys(&keys);
            }
            println!("status: rotated");
            Ok(())
        }
        RequestEvent::Completed(_) => Err("unexpected command result".to_owned()),
        RequestEvent::Failed(error) => Err(backend::format_command_error(&error)),
        _ => Err("unexpected command event".to_owned()),
    }
}
