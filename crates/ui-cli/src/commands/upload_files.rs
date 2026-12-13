use crate::backend;
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use std::path::PathBuf;
use std::time::Duration;

/// Upload files to a folder.
pub fn handle(core: &CoreHandle, parent_id: &str, paths: &[String]) -> Result<(), String> {
    let parent_id =
        parent_id.parse::<types::NodeId>().map_err(|e| format!("invalid --parent-id: {e}"))?;
    let paths: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    let handle =
        backend::submit_upload_files(core, parent_id, paths).map_err(|e| e.code().to_owned())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(30)) else {
        return Err("upload-files timed out".to_owned());
    };
    print_command_result(event)?;
    Ok(())
}

fn print_command_result(event: RequestEvent) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::UploadCompleted { files } => {
                println!("upload-files: ok files={}", files.len());
                for file in &files {
                    println!("  id={} name={} kind={:?}", file.node_id, file.name, file.kind);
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
