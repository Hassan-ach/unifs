use crate::backend;
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use std::time::Duration;
use types::NodeId;

/// Rename a node.
pub fn handle(core: &CoreHandle, node_id: &str, new_name: &str) -> Result<(), String> {
    let node_id = node_id.parse::<NodeId>().map_err(|e| format!("invalid --node-id: {e}"))?;
    let handle = backend::submit_rename(core, node_id, new_name.to_owned())
        .map_err(|e| e.code().to_owned())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10)) else {
        return Err("rename timed out".to_owned());
    };
    print_command_result(event)?;
    Ok(())
}

fn print_command_result(event: RequestEvent) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::Renamed { node_id, name } => {
                println!("rename: ok id={node_id} new_name={name}");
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
