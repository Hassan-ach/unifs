use std::rc::Rc;

use nsh_base::theme;
use nsh_core::prelude::*;
use protocol::{Command, Query, QueryResult, SecretString};
use types::{EncryptionMode, RequestId};

use crate::services::daemon_command::run_command;
use crate::services::protocol_ui::run_query;
use crate::state::AppState;
use crate::ui::{
    button as ui_button, error_notice, input, ok_notice, password_input, section, workspace_page,
    ButtonSize, ButtonVariant, PasswordInputProps,
};

pub struct SettingsProps {
    pub state: AppState,
}

pub fn settings(props: SettingsProps) -> impl IntoElement {
    let state = props.state.clone();
    let encryption = signal(None::<EncryptionMode>);
    let password_at_launch = signal(None::<bool>);
    let copies_present = signal(0u8);
    let copies_total = signal(0u8);
    let recovery_acknowledged = signal(false);
    let recovery_loaded = signal(false);
    let load_error = signal(None::<String>);
    let action_error = signal(None::<String>);
    let action_ok = signal(None::<String>);
    let loaded = signal(false);
    let busy = signal(false);

    let current_password = signal(String::new());
    let new_password = signal(String::new());
    let vault_password = signal(String::new());
    let operation_label = signal(String::new());
    let operation_request_id = signal(String::new());
    let unused_confirm = signal(String::new());

    let reload: Rc<dyn Fn()> = {
        let state = state.clone();
        Rc::new(move || {
            let client = state.daemon_client();
            spawn(async move {
                let settings_result = run_query(&client, Query::GetSettings, |result| match result {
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
                        encryption.set(Some(settings.encryption_default));
                        password_at_launch.set(Some(settings.password_at_launch));
                        load_error.set(None);
                        loaded.set(true);
                    }
                    Err(message) => load_error.set(Some(message)),
                }
                if let Ok(status) = recovery_result {
                    copies_present.set(status.copies_present);
                    copies_total.set(status.copies_total);
                    recovery_acknowledged.set(status.acknowledged);
                    recovery_loaded.set(true);
                }
            });
        })
    };

    let state_loader = state.clone();
    let reload_effect = reload.clone();
    effect(move || {
        if !state_loader.connection_status().get().is_connected() {
            encryption.set(None);
            password_at_launch.set(None);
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

    workspace_page(
        "Settings",
        "Vault password, encryption, and recovery.",
        view()
            .flex_col()
            .gap_4()
            .child(ui_button(
                ButtonVariant::Secondary,
                ButtonSize::Medium,
                || false,
                {
                    let reload = reload.clone();
                    move || reload()
                },
                text("Refresh"),
            ))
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
                        view()
                            .flex_col()
                            .gap_4()
                            .child(section(
                                "New uploads",
                                "Default for files added from this device.",
                                view()
                                    .flex_col()
                                    .gap_2()
                                    .child(
                                        text(move || match encryption.get() {
                                            Some(EncryptionMode::Encrypted) => {
                                                "Default: encrypted".to_owned()
                                            }
                                            Some(EncryptionMode::Plain) => {
                                                "Default: stored as plain files".to_owned()
                                            }
                                            None => "Default: unknown".to_owned(),
                                        })
                                        .text_sm()
                                        .text_color(move || theme().foreground),
                                    )
                                    .child(
                                        view()
                                            .flex_row()
                                            .gap_2()
                                            .child(ui_button(
                                                ButtonVariant::Primary,
                                                ButtonSize::Medium,
                                                move || busy.get(),
                                                {
                                                    let run = run.clone();
                                                    move || {
                                                        run(
                                                            Command::SetEncryptionDefault {
                                                                mode: EncryptionMode::Encrypted,
                                                            },
                                                            "New uploads will be encrypted",
                                                        )
                                                    }
                                                },
                                                text("Encrypted"),
                                            ))
                                            .child(ui_button(
                                                ButtonVariant::Secondary,
                                                ButtonSize::Medium,
                                                move || busy.get(),
                                                {
                                                    let run = run.clone();
                                                    move || {
                                                        run(
                                                            Command::SetEncryptionDefault {
                                                                mode: EncryptionMode::Plain,
                                                            },
                                                            "New uploads will be stored as plain files",
                                                        )
                                                    }
                                                },
                                                text("Plain"),
                                            )),
                                    ),
                            ))
                            .child(section(
                                "Unlock",
                                "Whether the daemon asks for the vault password when it starts.",
                                setting_row(
                                    "Password at launch",
                                    move || match password_at_launch.get() {
                                        Some(true) => "Required".to_owned(),
                                        Some(false) => "Not required".to_owned(),
                                        None => "Unknown".to_owned(),
                                    },
                                ),
                            ))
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
                    let run = run_simple_command.clone();
                    move || {
                        section(
                            "Recovery keys",
                            "Printable backups if you forget the vault password.",
                            view()
                                .flex_col()
                                .gap_2()
                                .child(
                                    text(move || {
                                        format!(
                                            "{} of {} copies on hand · acknowledged: {}",
                                            copies_present.get(),
                                            copies_total.get(),
                                            recovery_acknowledged.get()
                                        )
                                    })
                                    .text_sm()
                                    .text_color(move || theme().foreground),
                                )
                                .child(ui_button(
                                    ButtonVariant::Secondary,
                                    ButtonSize::Medium,
                                    move || busy.get(),
                                    {
                                        let run = run.clone();
                                        move || {
                                            let password = vault_password.get();
                                            if password.is_empty() {
                                                action_error.set(Some(
                                                    "Enter vault password below first".to_owned(),
                                                ));
                                                return;
                                            }
                                            run(
                                                Command::RegenerateRecoveryKeys {
                                                    password: SecretString::new(password),
                                                },
                                                "Recovery keys regenerated",
                                            );
                                        }
                                    },
                                    text("Regenerate keys"),
                                ))
                                .child(ui_button(
                                    ButtonVariant::Secondary,
                                    ButtonSize::Medium,
                                    move || busy.get(),
                                    {
                                        let run = run.clone();
                                        move || {
                                            run(
                                                Command::ConfirmRecoveryKeysSaved,
                                                "Recovery keys confirmed",
                                            );
                                        }
                                    },
                                    text("I saved the keys"),
                                ))
                                .child(ui_button(
                                    ButtonVariant::Secondary,
                                    ButtonSize::Medium,
                                    move || busy.get(),
                                    {
                                        let run = run.clone();
                                        move || {
                                            run(
                                                Command::AcknowledgeRecoveryKeys,
                                                "Recovery keys acknowledged",
                                            )
                                        }
                                    },
                                    text("Acknowledge keys"),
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
                            let run = run_simple_command.clone();
                            move || {
                                let password = vault_password.get();
                                if password.is_empty() {
                                    action_error.set(Some("Enter vault password".to_owned()));
                                    return;
                                }
                                run(
                                    Command::RotateVaultKey {
                                        password: SecretString::new(password),
                                    },
                                    "Vault key rotation started",
                                );
                            }
                        },
                        text("Rotate vault key"),
                    )),
            ))
            .child(section(
                "Operation label",
                "Name a running task by its request id.",
                view()
                    .flex_col()
                    .gap_2()
                    .child(input(input::InputProps {
                        placeholder: "Request UUID".to_owned(),
                        value: operation_request_id,
                        masked: false,
                    }))
                    .child(input(input::InputProps {
                        placeholder: "Label".to_owned(),
                        value: operation_label,
                        masked: false,
                    }))
                    .child(ui_button(
                        ButtonVariant::Secondary,
                        ButtonSize::Medium,
                        move || busy.get(),
                        {
                            let run = run_simple_command.clone();
                            let state = state.clone();
                            move || {
                                let id_text = operation_request_id.get();
                                let label = operation_label.get();
                                let Ok(request_id) = uuid::Uuid::parse_str(&id_text) else {
                                    action_error.set(Some("Invalid request UUID".to_owned()));
                                    return;
                                };
                                if label.is_empty() {
                                    action_error.set(Some("Label cannot be empty".to_owned()));
                                    return;
                                }
                                run(
                                    Command::LabelOperation {
                                        request_id: RequestId::from_uuid(request_id),
                                        label,
                                    },
                                    "Operation labeled",
                                );
                                state.bump_operations();
                            }
                        },
                        text("Apply label"),
                    )),
            )),
    )
}

fn setting_row(
    label: &'static str,
    value: impl Fn() -> String + 'static,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .p_3()
        .rounded(move || theme().radius)
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .child(
            text(label)
                .text_sm()
                .text_color(move || theme().muted_foreground),
        )
        .child(text(value).text_sm().text_color(move || theme().foreground))
}
