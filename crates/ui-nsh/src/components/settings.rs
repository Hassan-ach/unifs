use nsh_core::prelude::*;
use protocol::{
    Command, Query, QueryResult, RecoveryStatusReport, SecretString, SettingsSnapshot,
};
use types::{EncryptionMode, RequestId};

use crate::services::daemon_command::run_command;
use crate::services::protocol_ui::run_query;
use crate::state::AppState;
use crate::ui::{
    button as ui_button, error_banner, input, password_input, section, ButtonSize, ButtonVariant,
    PasswordInputProps,
};

pub struct SettingsProps {
    pub state: AppState,
}

pub fn settings(props: SettingsProps) -> impl IntoElement {
    let state = props.state.clone();
    let snapshot = signal(None::<SettingsSnapshot>);
    let recovery = signal(None::<RecoveryStatusReport>);
    let load_error = signal(None::<String>);
    let action_error = signal(None::<String>);
    let action_ok = signal(None::<String>);
    let loading = signal(false);
    let busy = signal(false);

    let current_password = signal(String::new());
    let new_password = signal(String::new());
    let vault_password = signal(String::new());
    let operation_label = signal(String::new());
    let operation_request_id = signal(String::new());
    let unused_confirm = signal(String::new());

    let reload: std::rc::Rc<dyn Fn()> = {
        let state = state.clone();
        let snapshot = snapshot;
        let recovery = recovery;
        let load_error = load_error;
        std::rc::Rc::new(move || {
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
                        snapshot.set(Some(settings));
                        load_error.set(None);
                    }
                    Err(message) => load_error.set(Some(message)),
                }
                if let Ok(status) = recovery_result {
                    recovery.set(Some(status));
                }
            });
        })
    };

    let state_loader = state.clone();
    let reload_effect = reload.clone();
    effect(move || {
        if !state_loader.connection_status().get().is_connected() {
            snapshot.set(None);
            recovery.set(None);
            return;
        }
        let _ = state_loader.session_epoch().get();
        loading.set(true);
        reload_effect();
        loading.set(false);
    });

    let run_simple_command: std::rc::Rc<dyn Fn(Command, &'static str)> = {
        let state = state.clone();
        let action_error = action_error;
        let action_ok = action_ok;
        let busy = busy;
        let reload = reload.clone();
        std::rc::Rc::new(move |command: Command, ok_message: &'static str| {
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

    let set_encryption: std::rc::Rc<dyn Fn(EncryptionMode)> = {
        let run = run_simple_command.clone();
        std::rc::Rc::new(move |mode| {
            run(Command::SetEncryptionDefault { mode }, "Encryption default updated");
        })
    };

    view()
        .flex_1()
        .flex_col()
        .gap_4()
        .p_4()
        .child(text("Settings").text_lg().font_weight(FontWeight::SEMIBOLD))
        .child(
            text("Vault commands exposed in the UI (maps to daemon IPC).")
                .text_sm()
                .text_color(move || nsh_base::theme().muted_foreground),
        )
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(ui_button(
                    ButtonVariant::Secondary,
                    ButtonSize::Medium,
                    false,
                    {
                        let reload = reload.clone();
                        move || reload()
                    },
                    text("Refresh"),
                )),
        )
        .when_some(load_error.get(), |this, message| this.child(error_banner(message)))
        .when_some(action_error.get(), |this, message| this.child(error_banner(message)))
        .when_some(action_ok.get(), |this, message| {
            this.child(
                text(message)
                    .text_sm()
                    .text_color(move || nsh_base::theme().primary),
            )
        })
        .child(when(
            move || loading.get() && snapshot.get().is_none(),
            || {
                text("Loading settings…")
                    .text_sm()
                    .text_color(move || nsh_base::theme().muted_foreground)
            },
        ))
        .when_some(snapshot.get(), |this, settings| {
            let encryption_default = settings.encryption_default;
            this.child(section(
                "SetEncryptionDefault",
                "Default encryption for new uploads.",
                view()
                    .flex_row()
                    .gap_2()
                    .child(ui_button(
                        if encryption_default == EncryptionMode::Encrypted {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Secondary
                        },
                        ButtonSize::Medium,
                        busy.get(),
                        {
                            let set_encryption = set_encryption.clone();
                            move || set_encryption(EncryptionMode::Encrypted)
                        },
                        text("Encrypted"),
                    ))
                    .child(ui_button(
                        if encryption_default == EncryptionMode::Plain {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Secondary
                        },
                        ButtonSize::Medium,
                        busy.get(),
                        {
                            let set_encryption = set_encryption.clone();
                            move || set_encryption(EncryptionMode::Plain)
                        },
                        text("Plain"),
                    )),
            ))
            .child(section(
                "GetSettings · password_at_launch",
                "Read-only: configured when the daemon starts.",
                setting_row(
                    "Password at launch",
                    if settings.password_at_launch {
                        "Required"
                    } else {
                        "Not required"
                    },
                ),
            ))
        })
        .child(section(
            "ChangePassword",
            "ChangePassword { current_password, new_password }",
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
                    busy.get(),
                    {
                        let run = run_simple_command.clone();
                        let current_password = current_password;
                        let new_password = new_password;
                        let action_error = action_error;
                        move || {
                            let current = current_password.get();
                            let new_p = new_password.get();
                            if current.is_empty() || new_p.is_empty() {
                                action_error.set(Some("Enter current and new password".to_owned()));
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
        .when_some(recovery.get(), |this, status| {
            let line = format!(
                "{} of {} copies on hand · acknowledged: {}",
                status.copies_present, status.copies_total, status.acknowledged
            );
            this.child(section(
                "GetRecoveryStatus",
                "Recovery key backup status from the daemon.",
                view()
                    .flex_col()
                    .gap_2()
                    .child(
                        text(line)
                            .text_sm()
                            .text_color(move || nsh_base::theme().foreground),
                    )
                    .child(ui_button(
                        ButtonVariant::Secondary,
                        ButtonSize::Medium,
                        busy.get(),
                        {
                            let run = run_simple_command.clone();
                            let vault_password = vault_password;
                            let action_error = action_error;
                            move || {
                                let password = vault_password.get();
                                if password.is_empty() {
                                    action_error
                                        .set(Some("Enter vault password below first".to_owned()));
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
                        text("RegenerateRecoveryKeys"),
                    ))
                    .child(ui_button(
                        ButtonVariant::Secondary,
                        ButtonSize::Medium,
                        busy.get(),
                        {
                            let run = run_simple_command.clone();
                            move || {
                                run(Command::ConfirmRecoveryKeysSaved, "Recovery keys confirmed");
                            }
                        },
                        text("ConfirmRecoveryKeysSaved"),
                    ))
                    .child(ui_button(
                        ButtonVariant::Secondary,
                        ButtonSize::Medium,
                        busy.get(),
                        {
                            let run = run_simple_command.clone();
                            move || {
                                run(Command::AcknowledgeRecoveryKeys, "Recovery keys acknowledged")
                            }
                        },
                        text("AcknowledgeRecoveryKeys"),
                    )),
            ))
        })
        .child(section(
            "RotateVaultKey",
            "RotateVaultKey { password }",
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
                    busy.get(),
                    {
                        let run = run_simple_command.clone();
                        let vault_password = vault_password;
                        let action_error = action_error;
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
            "LabelOperation",
            "LabelOperation { request_id, label } — set a friendly label on a running operation.",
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
                    busy.get(),
                    {
                        let run = run_simple_command.clone();
                        let operation_request_id = operation_request_id;
                        let operation_label = operation_label;
                        let action_error = action_error;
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
        ))
}

fn setting_row(label: &'static str, value: &'static str) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .p_3()
        .rounded(move || nsh_base::theme().radius)
        .bg(move || nsh_base::theme().card)
        .border_1()
        .border_color(move || nsh_base::theme().border)
        .child(
            text(label)
                .text_sm()
                .text_color(move || nsh_base::theme().muted_foreground),
        )
        .child(text(value).text_sm().text_color(move || nsh_base::theme().foreground))
}