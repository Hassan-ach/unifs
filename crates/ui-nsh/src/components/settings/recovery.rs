use nsh_core::prelude::*;
use protocol::{Command, CommandResult, SecretString};

use crate::services::daemon_command::run_command_result;
use crate::ui::theme;
use crate::ui::{
    button as ui_button, overlay_dialog, password_input, section, ButtonSize, ButtonVariant,
    PasswordInputProps,
};

use super::SettingsContext;

pub fn recovery_section(context: SettingsContext) -> impl IntoElement {
    let state = context.state.clone();
    let show_keys = context.show_keys();
    let download_keys = context.download_keys();
    let reload = context.reload();
    let copies_present = context.copies_present;
    let copies_total = context.copies_total;
    let vault_password = context.vault_password;
    let busy = context.busy;
    let action_error = context.action_error;
    let action_ok = context.action_ok;
    let pending_keys = context.pending_keys;
    let keys_dialog_open = context.keys_dialog_open;
    let unused_confirm = context.unused_confirm;
    section(
        "Recovery keys",
        "Printable backups if you forget the vault password. Regenerating replaces the current set; download the new keys before closing.",
        view()
            .flex_col()
            .gap_2()
            .child(
                text(move || {
                    format!(
                        "{} of {} copies on hand",
                        copies_present.get(),
                        copies_total.get()
                    )
                })
                .text_sm()
                .text_color(move || theme().foreground),
            )
            .child(password_input(PasswordInputProps {
                label: "Vault password".to_owned(),
                placeholder: "Vault password".to_owned(),
                value: vault_password,
                confirm: false,
                confirm_value: unused_confirm,
            }))
            .child(ui_button(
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
                            action_error.set(Some("Enter vault password first".to_owned()));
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
                                Command::RegenerateRecoveryKeys {
                                    password: SecretString::new(password),
                                },
                            )
                            .await
                            {
                                Ok(CommandResult::RecoveryKeysRegenerated { keys }) => {
                                    show_keys(keys);
                                    reload();
                                }
                                Ok(_) => action_error
                                    .set(Some("Unexpected regenerate-keys reply".to_owned())),
                                Err(message) => action_error.set(Some(message)),
                            }
                            busy.set(false);
                        });
                    }
                },
                text("Regenerate keys"),
            ))
            .child(when(
                move || pending_keys.get().is_some() && !keys_dialog_open.get(),
                {
                    let download_keys = download_keys.clone();
                    move || {
                        ui_button(
                            ButtonVariant::Primary,
                            ButtonSize::Medium,
                            move || busy.get(),
                            {
                                let download_keys = download_keys.clone();
                                move || {
                                    keys_dialog_open.set(true);
                                    download_keys();
                                }
                            },
                            text("Download recovery keys"),
                        )
                    }
                },
            )),
    )
}

pub fn keys_dialog(context: SettingsContext) -> impl IntoElement {
    let pending_keys = context.pending_keys;
    let keys_dialog_open = context.keys_dialog_open;
    let busy = context.busy;
    let download_keys = context.download_keys();
    overlay_dialog(
        "Download recovery keys",
        "Save these keys to a file you keep offline. They are shown only once.",
        move || keys_dialog_open.set(false),
        view()
            .flex_col()
            .gap_3()
            .child(each(
                move || pending_keys.get().unwrap_or_default(),
                |key: &String| key.clone(),
                |key: ReadSignal<String>, index| {
                    text(move || format!("{}. {}", index.get() + 1, key.get()))
                        .font_family("monospace")
                        .text_sm()
                        .text_color(move || theme().foreground)
                },
            ))
            .child(
                view()
                    .flex_row()
                    .gap_2()
                    .child(ui_button(
                        ButtonVariant::Primary,
                        ButtonSize::Medium,
                        move || busy.get(),
                        {
                            let download_keys = download_keys.clone();
                            move || download_keys()
                        },
                        text("Download"),
                    ))
                    .child(ui_button(
                        ButtonVariant::Secondary,
                        ButtonSize::Medium,
                        || false,
                        move || keys_dialog_open.set(false),
                        text("Later"),
                    )),
            ),
    )
}
