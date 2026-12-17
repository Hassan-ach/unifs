use crate::backend;
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use types::EncryptionMode;

pub fn handle(core: &CoreHandle, password: &str, encryption: &str) -> Result<(), String> {
    let mode = match encryption {
        "encrypted" => EncryptionMode::Encrypted,
        "plain" => EncryptionMode::Plain,
        other => {
            return Err(format!("invalid --encryption '{other}' (use 'encrypted' or 'plain')"))
        }
    };
    let handle =
        backend::submit_create_vault(core, password.to_owned(), mode).map_err(|e| e.to_string())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, backend::CREATE_VAULT_TIMEOUT)
    else {
        return Err(
            "create-vault timed out while uploading vault metadata to Google Drive".to_owned()
        );
    };
    print_command_result(event, &mode)?;
    Ok(())
}

fn encryption_mode_label(mode: EncryptionMode) -> &'static str {
    match mode {
        EncryptionMode::Encrypted => "encrypted",
        EncryptionMode::Plain => "plain",
    }
}

fn print_command_result(event: RequestEvent, mode: &EncryptionMode) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::VaultCreated { recovery_keys, .. } => {
                println!("encryption: {}", encryption_mode_label(*mode));
                if let Some(keys) = recovery_keys {
                    crate::commands::print_recovery_keys(&keys);
                }
                println!("status: created");
            }
            _ => {
                eprintln!("unifs: unexpected command result");
            }
        },
        RequestEvent::Failed(error) => {
            return Err(backend::format_command_error(&error));
        }
        _ => {
            eprintln!("unifs: unexpected command event");
        }
    }
    Ok(())
}
