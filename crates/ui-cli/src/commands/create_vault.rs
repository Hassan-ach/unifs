use crate::backend;
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use std::time::Duration;
use types::EncryptionMode;

/// Create a vault.
pub fn handle(core: &CoreHandle, password: &str, encryption: &str) -> Result<(), String> {
    let mode = match encryption {
        "encrypted" => EncryptionMode::Encrypted,
        "plain" => EncryptionMode::Plain,
        other => {
            return Err(format!("invalid --encryption '{other}' (use 'encrypted' or 'plain')"))
        }
    };
    let handle = backend::submit_create_vault(core, password.to_owned(), mode)
        .map_err(|e| e.code().to_owned())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10)) else {
        return Err("create-vault timed out".to_owned());
    };
    print_command_result(event)?;
    Ok(())
}

fn print_command_result(event: RequestEvent) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::VaultCreated { vault_id, encryption_default, .. } => {
                println!("create-vault: ok vault_id={vault_id} encryption={encryption_default:?}");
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
