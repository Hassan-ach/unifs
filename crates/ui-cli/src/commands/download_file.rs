use crate::backend;
use crate::commands::require_unlocked_vault;
use crate::commands::resolve::resolve_file_path;
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use std::path::{Path, PathBuf};

pub fn handle(core: &CoreHandle, name: &str, destination: &str) -> Result<(), String> {
    require_unlocked_vault(core)?;
    let file_id = resolve_file_path(core, name)?;
    let dest = resolve_destination(destination, last_segment(name))?;
    let handle =
        backend::submit_download_file(core, file_id, dest.clone()).map_err(|e| e.to_string())?;
    let Some(event) = backend::wait_for_command_terminal_until_done(&handle) else {
        return Err(
            "file download did not finish: the daemon connection was lost. Make sure the vault is unlocked (run 'unifs-cli session state' to check)."
                .to_owned(),
        );
    };
    print_command_result(event, name, &dest)?;
    Ok(())
}

fn last_segment(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, leaf)| leaf)
}

fn resolve_destination(destination: &str, file_name: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(destination);
    let is_dir =
        path.is_dir() || destination.ends_with('/') || destination == "." || destination == "..";
    let joined = if is_dir { path.join(file_name) } else { path };
    std::path::absolute(joined).map_err(|error| format!("destination: {error}"))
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

#[cfg(test)]
mod tests {
    use super::{last_segment, resolve_destination};

    #[test]
    fn a_relative_download_path_is_absolute_in_the_client() {
        let cwd = std::env::current_dir().expect("cwd");
        let directory = resolve_destination("./", "README.md").expect("directory destination");
        assert_eq!(directory, cwd.join("README.md"));
        let file = resolve_destination("notes/out.md", "README.md").expect("file destination");
        assert_eq!(file, cwd.join("notes/out.md"));
    }

    #[test]
    fn a_directory_destination_receives_only_the_last_vault_path_segment() {
        let cwd = std::env::current_dir().expect("cwd");
        let directory = resolve_destination("./", last_segment("Docs/notes.txt"))
            .expect("directory destination");
        assert_eq!(directory, cwd.join("notes.txt"));
    }
}
