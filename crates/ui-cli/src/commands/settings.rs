use crate::backend;
use crate::commands::require_unlocked_vault;
use protocol::CoreHandle;
use protocol::QueryResult;
use std::time::Duration;

pub fn handle(core: &CoreHandle) -> Result<(), String> {
    require_unlocked_vault(core)?;
    let handle = backend::query_settings(core).map_err(|e| e.to_string())?;
    let result = backend::wait_for_query_result(&handle, Duration::from_secs(10)).map_err(|failure| {
        failure.describe(
            "settings query timed out. Make sure the vault is unlocked (run 'unifs-cli session state' to check).",
        )
    })?;
    print_query_result(result)?;
    Ok(())
}

fn encryption_default_label(mode: types::EncryptionMode) -> &'static str {
    match mode {
        types::EncryptionMode::Encrypted => "encrypted",
        types::EncryptionMode::Plain => "plain",
    }
}

fn print_query_result(result: QueryResult) -> Result<(), String> {
    match result {
        QueryResult::Settings(settings) => {
            println!(
                "encryption_default: {}",
                encryption_default_label(settings.encryption_default)
            );
            println!("password_at_launch: {}", settings.password_at_launch);
            for warning in &settings.warnings {
                println!("warning: {warning}");
            }
        }
        _ => {
            eprintln!("unifs: unexpected query result");
        }
    }
    Ok(())
}
