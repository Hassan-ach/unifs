use crate::backend;
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
pub fn handle(core: &CoreHandle, password: &str) -> Result<(), String> {
    let handle =
        backend::submit_unlock_vault(core, password.to_owned()).map_err(|e| e.to_string())?;
    let Some(event) =
        backend::wait_for_command_terminal(&handle, backend::DEFAULT_COMMAND_TIMEOUT)
    else {
        return Err("unlock-vault timed out".to_owned());
    };
    print_command_result(event)?;
    Ok(())
}

fn print_command_result(event: RequestEvent) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::VaultUnlocked { method, .. } => {
                println!("method: {:?}", method);
                println!("status: unlocked");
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
