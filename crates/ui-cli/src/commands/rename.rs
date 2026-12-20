use crate::backend;
use crate::commands::require_unlocked_vault;
use crate::commands::resolve::resolve_node_path;
use crate::commands::runner;
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;

pub fn handle(
    core: &CoreHandle,
    old_name: &str,
    new_name: &str,
    detach: bool,
) -> Result<(), String> {
    require_unlocked_vault(core)?;
    let node_id = resolve_node_path(core, old_name)?;
    let handle =
        backend::submit_rename(core, node_id, new_name.to_owned()).map_err(|e| e.to_string())?;
    let Some(event) = runner::finish(core, handle, detach, "rename")? else {
        return Ok(());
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
