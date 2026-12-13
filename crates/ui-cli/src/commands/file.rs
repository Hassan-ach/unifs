use crate::backend;
use crate::commands::require_unlocked_vault;
use crate::commands::resolve::{resolve_file, root_node_id};
use protocol::CoreHandle;
use protocol::QueryResult;
use std::time::Duration;

/// Get file details.
pub fn handle(core: &CoreHandle, name: &str) -> Result<(), String> {
    require_unlocked_vault(core)?;
    let file_id = resolve_file(core, root_node_id(), name)?;
    let handle = backend::query_file(core, file_id).map_err(|e| e.code().to_owned())?;
    let Some(result) = backend::wait_for_query_result(&handle, Duration::from_secs(10)) else {
        return Err("file query timed out. Make sure the vault is unlocked (run 'unifs-cli session-state' to check).".to_owned());
    };
    print_file_detail(result)?;
    Ok(())
}

fn kind_label(kind: types::NodeKind) -> &'static str {
    match kind {
        types::NodeKind::File => "file",
        types::NodeKind::Folder => "folder",
    }
}

fn encryption_label(mode: types::EncryptionMode) -> &'static str {
    match mode {
        types::EncryptionMode::Encrypted => "encrypted",
        types::EncryptionMode::Plain => "plain",
    }
}

fn status_label(status: types::NodeStatus) -> &'static str {
    match status {
        types::NodeStatus::Complete => "complete",
        types::NodeStatus::Flagged => "flagged",
        types::NodeStatus::Deleting => "deleting",
        types::NodeStatus::Pending => "pending",
    }
}

fn print_file_detail(result: QueryResult) -> Result<(), String> {
    match result {
        QueryResult::File(detail) => {
            let node = &detail.node;
            println!("name: {}", node.name);
            println!("kind: {}", kind_label(node.kind));
            if let Some(size) = node.size_bytes {
                println!("size: {} bytes", size);
            }
            println!(
                "encryption: {}",
                node.encryption_mode.map(encryption_label).unwrap_or("unknown")
            );
            println!("status: {}", status_label(node.status));
            if let Some(mime) = &detail.mime_type {
                println!("mime_type: {}", mime);
            }
        }
        _ => {
            eprintln!("unifs: unexpected query result");
        }
    }
    Ok(())
}
