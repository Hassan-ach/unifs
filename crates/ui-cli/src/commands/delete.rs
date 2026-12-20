use crate::backend;
use crate::commands::require_unlocked_vault;
use crate::commands::resolve::resolve_node_path;
use crate::commands::runner;
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;

pub fn handle(core: &CoreHandle, name: &str, detach: bool) -> Result<(), String> {
    require_unlocked_vault(core)?;
    let node_id = resolve_node_path(core, name)?;
    let handle = backend::submit_delete(core, node_id).map_err(|e| e.to_string())?;
    let Some(event) = runner::finish(core, handle, detach, "delete")? else {
        return Ok(());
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
