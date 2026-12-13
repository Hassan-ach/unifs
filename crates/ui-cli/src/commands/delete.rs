use crate::backend;
use crate::commands::require_unlocked_vault;
use crate::commands::resolve::{resolve_node, root_node_id};
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use std::time::Duration;

/// Delete a node.
pub fn handle(core: &CoreHandle, name: &str) -> Result<(), String> {
    require_unlocked_vault(core)?;
    let node_id = resolve_node(core, root_node_id(), name)?;
    let handle = backend::submit_delete(core, node_id).map_err(|e| e.code().to_owned())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10)) else {
        return Err(
            "delete timed out. Make sure the vault is unlocked (run 'unifs-cli session-state' to check)."
                .to_owned(),
        );
    };
    print_command_result(event, name)?;
    Ok(())
}

fn print_command_result(event: RequestEvent, name: &str) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::Deleted { node_id: _ } => {
                println!("name: {}", name);
                println!("kind: node");
                println!("status: deleted");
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
