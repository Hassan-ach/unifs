use crate::backend;
use crate::commands::require_unlocked_vault;
use crate::commands::resolve::{resolve_folder, resolve_node, root_node_id};
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use std::time::Duration;

/// Move a node to a new parent folder.
pub fn handle(core: &CoreHandle, name: &str, new_parent: &str) -> Result<(), String> {
    require_unlocked_vault(core)?;
    let node_id = resolve_node(core, root_node_id(), name)?;
    let new_parent_id = resolve_folder(core, root_node_id(), new_parent)?;
    let handle =
        backend::submit_move(core, node_id, new_parent_id).map_err(|e| e.code().to_owned())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10)) else {
        return Err(
            "move timed out. Make sure the vault is unlocked (run 'unifs-cli session-state' to check)."
                .to_owned(),
        );
    };
    print_command_result(event, name, new_parent)?;
    Ok(())
}

fn print_command_result(event: RequestEvent, name: &str, new_parent: &str) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::Moved { node_id: _, parent_id: _ } => {
                println!("name: {}", name);
                println!("new_parent: {}", new_parent);
                println!("status: moved");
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
