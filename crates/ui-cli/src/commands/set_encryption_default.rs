use crate::backend;
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use std::time::Duration;
use types::EncryptionMode;

/// Set the default encryption mode.
pub fn handle(core: &CoreHandle, mode: &str) -> Result<(), String> {
    let mode = match mode {
        "encrypted" => EncryptionMode::Encrypted,
        "plain" => EncryptionMode::Plain,
        other => return Err(format!("invalid --mode '{other}' (use 'encrypted' or 'plain')")),
    };
    let handle =
        backend::submit_set_encryption_default(core, mode).map_err(|e| e.code().to_owned())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10)) else {
        return Err("set-encryption-default timed out".to_owned());
    };
    print_command_result(event)?;
    Ok(())
}

fn print_command_result(event: RequestEvent) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::EncryptionDefaultSet { mode } => {
                println!("set-encryption-default: ok mode={mode:?}");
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
