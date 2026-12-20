use crate::backend;
use crate::commands::require_unlocked_vault;
use crate::commands::resolve::{resolve_folder_path, root_node_id};
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use std::path::PathBuf;

fn local_path(path: &str) -> Result<PathBuf, String> {
    let absolute = std::path::absolute(path).map_err(|error| format!("{path}: {error}"))?;
    let metadata = std::fs::metadata(&absolute).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => format!("'{path}' does not exist"),
        _ => format!("'{path}': {error}"),
    })?;
    if !metadata.is_file() {
        return Err(format!("'{path}' is a directory; only files can be uploaded"));
    }
    Ok(absolute)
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
        Some(parent) => resolve_folder_path(core, parent)?,
        None => root_node_id(),
    };
    let paths = paths.iter().map(|path| local_path(path)).collect::<Result<Vec<_>, _>>()?;
    let handle = backend::submit_upload_files(core, parent_id, paths).map_err(|e| e.to_string())?;
    let Some(event) = backend::wait_for_command_terminal_until_done(&handle) else {
        return Err(
            "file upload did not finish: the daemon connection was lost. Make sure the vault is unlocked (run 'unifs-cli session state' to check)."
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

#[cfg(test)]
mod tests {
    use super::local_path;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static FIXTURE_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn fixture_path(label: &str) -> PathBuf {
        let n = FIXTURE_COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("unifs-cli-upload-{label}-{}-{n}", std::process::id()))
    }

    #[test]
    fn a_regular_file_is_accepted() {
        let path = fixture_path("file");
        std::fs::write(&path, b"data").expect("write fixture");
        let path_str = path.to_str().expect("utf-8 fixture path");
        let result = local_path(path_str);
        std::fs::remove_file(&path).expect("remove fixture");
        assert_eq!(result.expect("regular file"), path);
    }

    #[test]
    fn a_directory_is_rejected_with_the_directory_message() {
        let path = fixture_path("dir");
        std::fs::create_dir(&path).expect("create fixture");
        let path_str = path.to_str().expect("utf-8 fixture path");
        let result = local_path(path_str);
        std::fs::remove_dir(&path).expect("remove fixture");
        assert_eq!(
            result.expect_err("directory"),
            format!("'{path_str}' is a directory; only files can be uploaded")
        );
    }

    #[test]
    fn a_missing_path_is_rejected_with_the_does_not_exist_message() {
        let path = fixture_path("missing");
        let path_str = path.to_str().expect("utf-8 fixture path");
        assert_eq!(
            local_path(path_str).expect_err("missing path"),
            format!("'{path_str}' does not exist")
        );
    }
}
