use nsh_core::prelude::*;
use protocol::{Command, CommandResult, SecretString};

use crate::services::daemon_command::run_command_result;
use crate::ui::{button as ui_button, section, ButtonSize, ButtonVariant};

use super::SettingsContext;

pub fn vault_key_section(context: SettingsContext) -> impl IntoElement {
    let state = context.state.clone();
    let show_keys = context.show_keys();
    let reload = context.reload();
    let vault_password = context.vault_password;
    let busy = context.busy;
    let action_error = context.action_error;
    let action_ok = context.action_ok;
    section(
        "Vault key",
        "Rotate the encryption key. Requires the current vault password.",
        view().flex_col().gap_3().child(ui_button(
            ButtonVariant::Secondary,
            ButtonSize::Medium,
            move || busy.get(),
            {
                let state = state.clone();
                let show_keys = show_keys.clone();
                let reload = reload.clone();
                move || {
                    let password = vault_password.get();
                    if password.is_empty() {
                        action_error
                            .set(Some("Enter vault password in Recovery keys first".to_owned()));
                        return;
                    }
                    let client = state.daemon_client();
                    let show_keys = show_keys.clone();
                    let reload = reload.clone();
                    action_error.set(None);
                    action_ok.set(None);
                    busy.set(true);
                    spawn(async move {
                        match run_command_result(
                            &client,
                            Command::RotateVaultKey { password: SecretString::new(password) },
                        )
                        .await
                        {
                            Ok(CommandResult::VaultKeyRotated { recovery_keys, .. }) => {
                                if let Some(keys) = recovery_keys {
                                    show_keys(keys);
                                }
                                action_ok.set(Some("Vault key rotation started".to_owned()));
                                reload();
                            }
                            Ok(_) => {
                                action_error.set(Some("Unexpected rotate-key reply".to_owned()))
                            }
                            Err(message) => action_error.set(Some(message)),
                        }
                        busy.set(false);
                    });
                }
            },
            text("Rotate vault key"),
        )),
    )
}
