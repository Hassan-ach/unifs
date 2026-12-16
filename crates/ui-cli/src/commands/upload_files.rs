use crate::backend;
use crate::commands::require_unlocked_vault;
use crate::commands::resolve::{resolve_folder, root_node_id};
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use std::path::PathBuf;
use std::time::Duration;

fn local_path(path: &str) -> Result<PathBuf, String> {
    std::path::absolute(path).map_err(|error| format!("{path}: {error}"))
}

fn kind_label(kind: types::NodeKind) -> &'static str {
    match kind {
        types::NodeKind::File => "file",
        types::NodeKind::Folder => "folder",
    }
}

pub fn handle(core: &CoreHandle, parent: Option<&str>, paths: &[String]) -> Result<(), String> {
    require_unlocked_vault(core)?;
    let parent_id = match parent {
        Some(parent) => resolve_folder(core, root_node_id(), parent)?,
        None => root_node_id(),
    };
    let paths = paths.iter().map(|path| local_path(path)).collect::<Result<Vec<_>, _>>()?;
    let handle = backend::submit_upload_files(core, parent_id, paths).map_err(|e| e.to_string())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(30)) else {
        return Err(
            "upload-files timed out. Make sure the vault is unlocked (run 'unifs-cli session-state' to check)."
                .to_owned(),
        );
    };
    print_command_result(event)?;
    Ok(())
}

fn print_command_result(event: RequestEvent) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::UploadCompleted { files } => {
                println!("files: {}", files.len());
                for file in &files {
                    println!("  - {} ({})", file.name, kind_label(file.kind));
                }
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
