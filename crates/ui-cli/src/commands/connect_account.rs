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
    print_command_result(event)?;
    Ok(())
}

fn print_command_result(event: RequestEvent) -> Result<(), String> {
    match event {
        RequestEvent::Completed(result) => match result {
            CommandResult::AccountConnected { account } => {
                println!(
                    "connect-account: ok id={} provider={:?} id={}",
                    account.account_id, account.provider, account.display_identifier
                );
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
