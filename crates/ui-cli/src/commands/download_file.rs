use crate::backend;
use crate::commands::require_unlocked_vault;
use crate::commands::resolve::{resolve_file, root_node_id};
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Download a file to a destination.
pub fn handle(core: &CoreHandle, name: &str, destination: &str) -> Result<(), String> {
    require_unlocked_vault(core)?;
    let file_id = resolve_file(core, root_node_id(), name)?;
    let dest = resolve_destination(destination, name)?;
    let handle = backend::submit_download_file(core, file_id, dest.clone())
        .map_err(|e| e.code().to_owned())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(30)) else {
        return Err(
            "download-file timed out. Make sure the vault is unlocked (run 'unifs-cli session-state' to check)."
                .to_owned(),
        );
    };
    print_command_result(event, name, &dest)?;
    Ok(())
}

/// If `destination` is a directory (or ends with `/`, `.`, or `..`),
/// append the file name to it. Otherwise use it as-is.
fn resolve_destination(destination: &str, file_name: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(destination);
    let is_dir =
        path.is_dir() || destination.ends_with('/') || destination == "." || destination == "..";
    if is_dir {
        Ok(path.join(file_name))
    } else {
        Ok(path)
    }
}

fn print_command_result(event: RequestEvent, name: &str, destination: &Path) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::DownloadCompleted { file_id: _, bytes_written } => {
                println!("file: {}", name);
                println!("destination: {}", destination.display());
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
