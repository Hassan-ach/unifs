use crate::backend;
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use std::time::Duration;
use types::NodeId;

/// Move a node to a new parent folder.
pub fn handle(core: &CoreHandle, node_id: &str, new_parent_id: &str) -> Result<(), String> {
    let node_id = node_id.parse::<NodeId>().map_err(|e| format!("invalid --node-id: {e}"))?;
    let new_parent_id =
        new_parent_id.parse::<NodeId>().map_err(|e| format!("invalid --new-parent-id: {e}"))?;
    let handle =
        backend::submit_move(core, node_id, new_parent_id).map_err(|e| e.code().to_owned())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10)) else {
        return Err("move timed out".to_owned());
    };
    print_command_result(event)?;
    Ok(())
}

fn print_command_result(event: RequestEvent) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::Moved { node_id, parent_id } => {
                println!("move: ok id={node_id} new_parent_id={parent_id}");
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
