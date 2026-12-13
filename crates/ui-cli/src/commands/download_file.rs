use crate::backend;
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use std::path::PathBuf;
use std::time::Duration;
use types::NodeId;

/// Download a file to a destination.
pub fn handle(core: &CoreHandle, file_id: &str, destination: &str) -> Result<(), String> {
    let file_id = file_id.parse::<NodeId>().map_err(|e| format!("invalid --file-id: {e}"))?;
    let handle = backend::submit_download_file(core, file_id, PathBuf::from(destination))
        .map_err(|e| e.code().to_owned())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(30)) else {
        return Err("download-file timed out".to_owned());
    };
    print_command_result(event)?;
    Ok(())
}

fn print_command_result(event: RequestEvent) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::DownloadCompleted { file_id, bytes_written } => {
                println!("download-file: ok file_id={file_id} bytes_written={bytes_written}");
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
