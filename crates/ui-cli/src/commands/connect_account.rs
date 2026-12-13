use crate::backend;
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use std::time::Duration;
use types::ProviderId;

/// Connect an account.
pub fn handle(core: &CoreHandle, provider: &str) -> Result<(), String> {
    let provider = ProviderId::try_from(provider.to_string())
        .map_err(|e| format!("invalid provider '{provider}': {e}"))?;
    let handle =
        backend::submit_connect_account(core, provider).map_err(|e| e.code().to_owned())?;
    let Some(event) = backend::wait_for_command_terminal(&handle, Duration::from_secs(10)) else {
        return Err("connect-account timed out".to_owned());
    };
    print_command_result(event, &provider)?;
    Ok(())
}

fn provider_label(provider: types::ProviderId) -> &'static str {
    match provider {
        types::ProviderId::Local => "local",
        types::ProviderId::Gdrive => "gdrive",
    }
}

fn print_command_result(event: RequestEvent, provider: &ProviderId) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::AccountConnected { account } => {
                println!("provider: {}", provider_label(account.provider));
                println!("identifier: {}", account.display_identifier);
                println!("status: connected");
            }
            _ => {
                eprintln!("unifs: unexpected command result");
            }
        },
        RequestEvent::Failed(error) => {
            if error.code.as_str() == "app.provider.unsupported" {
                return Err(format!(
                    "the '{provider:?}' provider is not available in this build.\n\
                     • To use the local provider, rebuild the CLI with:\n\
                       cargo build -p ui-cli --features local-provider\n\
                     • To connect Google Drive instead, run:\n\
                       unifs-cli connect-account gdrive"
                ));
            }
            return Err(format!("command failed: code={} kind={:?}", error.code, error.kind));
        }
        _ => {
            eprintln!("unifs: unexpected command event");
        }
    }
    Ok(())
}
