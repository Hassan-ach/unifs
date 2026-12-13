use crate::backend;
use crate::commands::require_unlocked_vault;
use crate::commands::resolve::{resolve_node, root_node_id};
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use std::time::Duration;

/// Rename a node.
pub fn handle(core: &CoreHandle, old_name: &str, new_name: &str) -> Result<(), String> {
    require_unlocked_vault(core)?;
    let node_id = resolve_node(core, root_node_id(), old_name)?;
    let handle = backend::submit_rename(core, node_id, new_name.to_owned())
        .map_err(|e| e.code().to_owned())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10)) else {
        return Err(
            "rename timed out. Make sure the vault is unlocked (run 'unifs-cli session-state' to check)."
                .to_owned(),
        );
    };
    print_command_result(event, old_name, new_name)?;
    Ok(())
}

fn print_command_result(
    event: RequestEvent,
    old_name: &str,
    _new_name: &str,
) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::Renamed { node_id: _, name } => {
                println!("old_name: {}", old_name);
                println!("new_name: {}", name);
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
