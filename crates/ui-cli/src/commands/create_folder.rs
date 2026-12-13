use crate::backend;
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use std::time::Duration;
use types::NodeId;

/// Create a folder.
pub fn handle(core: &CoreHandle, parent_id: &str, name: &str) -> Result<(), String> {
    let parent_id = parent_id.parse::<NodeId>().map_err(|e| format!("invalid --parent-id: {e}"))?;
    let handle = backend::submit_create_folder(core, parent_id, name.to_owned())
        .map_err(|e| e.code().to_owned())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10)) else {
        return Err("create-folder timed out".to_owned());
    };
    print_command_result(event)?;
    Ok(())
}

fn print_command_result(event: RequestEvent) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::FolderCreated { folder } => {
                println!(
                    "create-folder: ok id={} name={} kind={:?}",
                    folder.node_id, folder.name, folder.kind
                );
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
