use crate::backend;
use crate::commands::require_unlocked_vault;
use crate::commands::resolve::{resolve_file, root_node_id};
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use std::path::PathBuf;
use std::time::Duration;

/// Download a file to a destination.
pub fn handle(core: &CoreHandle, name: &str, destination: &str) -> Result<(), String> {
    require_unlocked_vault(core)?;
    let file_id = resolve_file(core, root_node_id(), name)?;
    let handle = backend::submit_download_file(core, file_id, PathBuf::from(destination))
        .map_err(|e| e.code().to_owned())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(30)) else {
        return Err(
            "download-file timed out. Make sure the vault is unlocked (run 'unifs-cli session-state' to check)."
                .to_owned(),
        );
    };
    print_command_result(event, name)?;
    Ok(())
}

fn print_command_result(event: RequestEvent, name: &str) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::DownloadCompleted { file_id: _, bytes_written } => {
                println!("file: {}", name);
                println!("destination: {}", bytes_written);
                println!("bytes_written: {}", bytes_written);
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
