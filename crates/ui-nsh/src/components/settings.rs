use std::rc::Rc;

use crate::ui::theme;
use nsh_core::file_dialog::SaveDialog;
use nsh_core::prelude::*;
use protocol::{Command, CommandResult, Query, QueryResult, RecoveryKeySet, SecretString};
use types::EncryptionMode;

use crate::services::daemon_command::{run_command, run_command_result};
use crate::services::protocol_ui::run_query;
use crate::state::AppState;
use crate::ui::{
    button as ui_button, error_notice, ok_notice, overlay_dialog, password_input, section,
    segmented_group, segmented_option, workspace_page, ButtonSize, ButtonVariant,
    PasswordInputProps,
};

pub struct SettingsProps {
    pub state: AppState,
}

pub fn settings(props: SettingsProps) -> impl IntoElement {
    let state = props.state.clone();
    let encryption = signal(EncryptionMode::Encrypted);
    let copies_present = signal(0u8);
    let copies_total = signal(0u8);
    let recovery_loaded = signal(false);
    let load_error = signal(None::<String>);
    let action_error = signal(None::<String>);
    let action_ok = signal(None::<String>);
    let loaded = signal(false);
    let busy = signal(false);
    let current_password = signal(String::new());
    let new_password = signal(String::new());
    let vault_password = signal(String::new());
    let unused_confirm = signal(String::new());
    let pending_keys = signal(None::<Vec<String>>);
    let keys_dialog_open = signal(false);

    let reload: Rc<dyn Fn()> = {
        let state = state.clone();
        Rc::new(move || {
            let client = state.daemon_client();
            spawn(async move {
                let settings_result =
                    run_query(&client, Query::GetSettings, |result| match result {
                        QueryResult::Settings(settings) => Ok(settings),
                        _ => Err("unexpected settings reply".to_owned()),
                    })
                    .await;
                let recovery_result =
                    run_query(&client, Query::GetRecoveryStatus, |result| match result {
                        QueryResult::RecoveryStatus(status) => Ok(status),
                        _ => Err("unexpected recovery reply".to_owned()),
                    })
                    .await;
                match settings_result {
                    Ok(settings) => {
                        encryption.set(settings.encryption_default);
                        load_error.set(None);
                        loaded.set(true);
                    }
                    Err(message) => {
                        loaded.set(false);
                        load_error.set(Some(message));
                    }
                }
                match recovery_result {
                    Ok(status) => {
                        copies_present.set(status.copies_present);
                        copies_total.set(status.copies_total);
                        recovery_loaded.set(true);
                    }
                    Err(message) => {
                        recovery_loaded.set(false);
                        if load_error.get().is_none() {
                            load_error.set(Some(message));
                        }
                    }
                }
            });
        })
    };

    let state_loader = state.clone();
    let reload_effect = reload.clone();
    effect(move || {
        if !state_loader.connection_status().get().is_connected() {
            recovery_loaded.set(false);
            loaded.set(false);
            return;
        }
        let _ = state_loader.session_epoch().get();
        reload_effect();
    });

    let run_simple_command: Rc<dyn Fn(Command, &'static str)> = {
        let reload = reload.clone();
        let state = state.clone();
        Rc::new(move |command: Command, ok_message: &'static str| {
            let client = state.daemon_client();
            action_error.set(None);
            action_ok.set(None);
            busy.set(true);
            let reload = reload.clone();
            spawn(async move {
                match run_command(&client, command).await {
                    Ok(()) => {
                        action_ok.set(Some(ok_message.to_owned()));
                        reload();
                    }
                    Err(message) => action_error.set(Some(message)),
                }
                busy.set(false);
            });
        })
    };

    let show_keys = Rc::new(move |keys: RecoveryKeySet| {
        pending_keys
            .set(Some(keys.keys().iter().map(|key| key.expose_secret().to_owned()).collect()));
        keys_dialog_open.set(true);
    });

    let download_keys: Rc<dyn Fn()> = {
        let state = state.clone();
        let reload = reload.clone();
        Rc::new(move || {
            let Some(keys) = pending_keys.get() else {
                return;
            };
            let client = state.daemon_client();
            let reload = reload.clone();
            busy.set(true);
            action_error.set(None);
            spawn(async move {
                let destination = match pick_save_path(
                    SaveDialog::new()
                        .file_name("unifs-recovery-keys.txt")
                        .title("Save recovery keys"),
                )
                .await
                {
                    Ok(Some(path)) => path,
                    Ok(None) => {
                        busy.set(false);
                        return;
                    }
                    Err(message) => {
                        action_error.set(Some(message));
                        busy.set(false);
                        return;
                    }
                };
                let body = keys
                    .iter()
                    .enumerate()
                    .map(|(index, key)| format!("{}. {key}", index + 1))
                    .collect::<Vec<_>>()
                    .join("\n");
                if let Err(error) = std::fs::write(&destination, body) {
                    action_error.set(Some(format!("Could not save the keys: {error}")));
                    busy.set(false);
                    return;
                }
                match run_command(&client, Command::ConfirmRecoveryKeysSaved).await {
                    Ok(()) => {
                        pending_keys.set(None);
                        keys_dialog_open.set(false);
                        action_ok.set(Some("Recovery keys saved".to_owned()));
                        reload();
                    }
                    Err(message) => action_error.set(Some(message)),
                }
                busy.set(false);
            });
        })
    };

    workspace_page(
        "Settings",
        "Vault password, encryption, and recovery.",
        view()
            .flex_col()
            .gap_4()
            .child(error_notice(load_error))
            .child(error_notice(action_error))
            .child(ok_notice(action_ok))
            .child(when(
                move || !loaded.get(),
                || {
                    text("Loading settings…")
                        .text_sm()
                        .text_color(move || theme().muted_foreground)
                },
            ))
            .child(when(
                move || loaded.get(),
                {
                    let run = run_simple_command.clone();
                    move || {
                        section(
                            "New uploads",
                            "Default for files added from this device.",
                            view()
                                .flex_col()
                                .gap_2()
                                .child(
                                    segmented_group()
                                        .child(segmented_option(
                                            encryption,
                                            EncryptionMode::Encrypted,
                                            "Encrypted",
                                            move || busy.get(),
                                            {
                                                let run = run.clone();
                                                move || {
                                                    encryption.set(EncryptionMode::Encrypted);
                                                    run(
                                                        Command::SetEncryptionDefault {
                                                            mode: EncryptionMode::Encrypted,
                                                        },
                                                        "New uploads will be encrypted",
                                                    )
                                                }
                                            },
                                        ))
                                        .child(segmented_option(
                                            encryption,
                                            EncryptionMode::Plain,
                                            "Plain",
                                            move || busy.get(),
                                            {
                                                let run = run.clone();
                                                move || {
                                                    encryption.set(EncryptionMode::Plain);
                                                    run(
                                                        Command::SetEncryptionDefault {
                                                            mode: EncryptionMode::Plain,
                                                        },
                                                        "New uploads will be stored as plain files",
                                                    )
                                                }
                                            },
                                        )),
                                ),
                        )
                    }
                },
            ))
            .child(section(
                "Password",
                "Change the password used to unlock this vault.",
                view()
                    .flex_col()
                    .gap_3()
                    .child(password_input(PasswordInputProps {
                        label: "Current password".to_owned(),
                        placeholder: "Current password".to_owned(),
                        value: current_password,
                        confirm: false,
                        confirm_value: unused_confirm,
                    }))
                    .child(password_input(PasswordInputProps {
                        label: "New password".to_owned(),
                        placeholder: "New password".to_owned(),
                        value: new_password,
                        confirm: false,
                        confirm_value: unused_confirm,
                    }))
                    .child(ui_button(
                        ButtonVariant::Primary,
                        ButtonSize::Medium,
                        move || busy.get(),
                        {
                            let run = run_simple_command.clone();
                            move || {
                                let current = current_password.get();
                                let new_p = new_password.get();
                                if current.is_empty() || new_p.is_empty() {
                                    action_error
                                        .set(Some("Enter current and new password".to_owned()));
                                    return;
                                }
                                run(
                                    Command::ChangePassword {
                                        current_password: SecretString::new(current),
                                        new_password: SecretString::new(new_p),
                                    },
                                    "Password changed",
                                );
                            }
                        },
                        text("Change password"),
                    )),
            ))
            .child(when(
                move || recovery_loaded.get(),
                {
                    let state = state.clone();
                    let show_keys = show_keys.clone();
                    let download_keys = download_keys.clone();
                    let reload = reload.clone();
                    move || {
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
                                                action_error.set(Some(
                                                    "Enter vault password first".to_owned(),
                                                ));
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
                                                    Ok(CommandResult::RecoveryKeysRegenerated {
                                                        keys,
                                                    }) => {
                                                        show_keys(keys);
                                                        reload();
                                                    }
                                                    Ok(_) => action_error.set(Some(
                                                        "Unexpected regenerate-keys reply"
                                                            .to_owned(),
                                                    )),
                                                    Err(message) => action_error.set(Some(message)),
                                                }
                                                busy.set(false);
                                            });
                                        }
                                    },
                                    text("Regenerate keys"),
                                ))
                                .child(when(
                                    move || {
                                        pending_keys.get().is_some() && !keys_dialog_open.get()
                                    },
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
                },
            ))
            .child(section(
                "Vault key",
                "Rotate the encryption key. Requires the current vault password.",
                view()
                    .flex_col()
                    .gap_3()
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
                                    action_error.set(Some(
                                        "Enter vault password in Recovery keys first".to_owned(),
                                    ));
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
                                        Command::RotateVaultKey {
                                            password: SecretString::new(password),
                                        },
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
                                        Ok(_) => action_error.set(Some(
                                            "Unexpected rotate-key reply".to_owned(),
                                        )),
                                        Err(message) => action_error.set(Some(message)),
                                    }
                                    busy.set(false);
                                });
                            }
                        },
                        text("Rotate vault key"),
                    )),
            ))
            .child(when(
                move || keys_dialog_open.get() && pending_keys.get().is_some(),
                {
                    let download_keys = download_keys.clone();
                    move || {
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
                                        text(move || {
                                            format!("{}. {}", index.get() + 1, key.get())
                                        })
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
                },
            )),
    )
}
