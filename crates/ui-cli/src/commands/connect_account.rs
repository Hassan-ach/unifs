use crate::backend;
use protocol::CommandResult;
use protocol::CoreHandle;
use protocol::RequestEvent;
use types::ProviderId;

use super::interrupt::InterruptGuard;

pub fn handle(core: &CoreHandle, provider: &str) -> Result<(), String> {
    let provider = parse_provider(provider)?;
    let handle = backend::submit_connect_account(core, provider).map_err(|e| e.to_string())?;
    let _interrupt_guard = InterruptGuard::install(core, handle.request_id());
    let Some(event) = backend::wait_for_command_terminal(&handle, backend::CONNECT_ACCOUNT_TIMEOUT)
    else {
        return Err(
            "connect-account timed out while waiting for Google sign-in to finish (up to ~5 minutes)"
                .to_owned(),
        );
    };
    print_command_result(event, &provider)?;
    Ok(())
}

fn parse_provider(provider: &str) -> Result<ProviderId, String> {
    ProviderId::try_from(provider.to_owned())
        .map_err(|_| format!("invalid provider '{provider}' (expected 'local' or 'gdrive')"))
}

fn provider_label(provider: types::ProviderId) -> &'static str {
    match provider {
        types::ProviderId::Local => "local",
        types::ProviderId::Gdrive => "gdrive",
    }
}

fn unsupported_provider_message(provider: ProviderId) -> String {
    match provider {
        ProviderId::Local => concat!(
            "the running daemon was built without the local provider.\n",
            "Rebuild and restart it with:\n",
            "  cargo build -p daemon --features dev-local-provider",
        ),
        ProviderId::Gdrive => concat!(
            "the gdrive provider is not configured in the running daemon.\n",
            "Set [gdrive] client_id and client_secret in the daemon config (see config.toml.example),\n",
            "then restart the daemon.",
        ),
    }
    .to_owned()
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
                return Err(unsupported_provider_message(*provider));
            }
            return Err(backend::format_command_error(&error));
        }
        _ => {
            eprintln!("unifs: unexpected command event");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{parse_provider, unsupported_provider_message};
    use types::ProviderId;

    #[test]
    fn an_unknown_provider_lists_the_valid_choices_without_internal_details() {
        let error = parse_provider("dropbox").expect_err("unknown provider");
        assert!(error.contains("'local'"), "{error}");
        assert!(error.contains("'gdrive'"), "{error}");
        assert!(!error.contains("types.internal"), "{error}");
    }

    #[test]
    fn a_known_provider_parses() {
        assert_eq!(parse_provider("local").expect("local"), ProviderId::Local);
        assert_eq!(parse_provider("gdrive").expect("gdrive"), ProviderId::Gdrive);
    }

    #[test]
    fn the_local_hint_names_the_daemon_feature() {
        let message = unsupported_provider_message(ProviderId::Local);
        assert!(message.contains("cargo build -p daemon"), "{message}");
        assert!(message.contains("dev-local-provider"), "{message}");
    }

    #[test]
    fn the_gdrive_hint_points_at_the_daemon_config_without_repeating_the_command() {
        let message = unsupported_provider_message(ProviderId::Gdrive);
        assert!(message.contains("daemon config"), "{message}");
        assert!(message.contains("[gdrive]"), "{message}");
        assert!(message.contains("client_id"), "{message}");
        assert!(message.contains("client_secret"), "{message}");
        assert!(message.contains("config.toml.example"), "{message}");
        assert!(!message.contains("account connect gdrive"), "{message}");
    }
}
