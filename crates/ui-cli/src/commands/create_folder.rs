use crate::backend;
use crate::commands::require_unlocked_vault;
use crate::commands::resolve::{resolve_folder, root_node_id};
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use std::time::Duration;

/// Create a folder.
pub fn handle(core: &CoreHandle, parent: Option<&str>, name: &str) -> Result<(), String> {
    require_unlocked_vault(core)?;
    let parent_id = match parent {
        Some(parent) => resolve_folder(core, root_node_id(), parent)?,
        None => root_node_id(),
    };
    let handle = backend::submit_create_folder(core, parent_id, name.to_owned())
        .map_err(|e| e.code().to_owned())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10)) else {
        return Err(
            "create-folder timed out. Make sure the vault is unlocked (run 'unifs-cli session-state' to check)."
                .to_owned(),
        );
    };
    print_command_result(event, parent, name)?;
    Ok(())
}

fn print_command_result(
    event: RequestEvent,
    parent: Option<&str>,
    _name: &str,
) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::FolderCreated { folder } => {
                println!("name: {}", folder.name);
                println!("kind: folder");
                match parent {
                    Some(p) => println!("parent: {}", p),
                    None => println!("parent: root"),
                }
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
