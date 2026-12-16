use nsh_core::element::View;
use nsh_core::prelude::*;
use protocol::{Command, Query, QueryResult, RequestEvent, SecretString};
use types::{EncryptionMode, ProviderId};

use crate::services::protocol_ui::{await_terminal_command, run_query, user_facing_error};
use crate::state::AppState;
use crate::ui::{button as ui_button, error_banner, password_input, ButtonSize, ButtonVariant};

pub struct VaultCreateProps {
    pub state: AppState,
}

pub fn vault_create(props: VaultCreateProps) -> View {
    let state = props.state.clone();

    let password = signal(String::new());
    let confirm = signal(String::new());
    let encryption = signal(true);
    let error = signal(None::<String>);
    let busy = signal(false);
    let connect_busy = signal(false);
    let storage_ready = signal(false);
    let list_error = signal(None::<String>);

    let state_probe = state.clone();
    effect(move || {
        let connected = state_probe.connection_status().get().is_connected();
        let epoch = state_probe.session_epoch().get();
        if !connected {
            storage_ready.set(false);
            return;
        }
        let _ = epoch;
        let client = state_probe.daemon_client();
        let storage_ready = storage_ready;
        let list_error = list_error;
        spawn(async move {
            match run_query(&client, Query::ListAccounts, |result| match result {
                QueryResult::Accounts(accounts) => Ok(accounts.accounts),
                _ => Err("unexpected accounts reply".to_owned()),
            })
            .await
            {
                Ok(accounts) => {
                    storage_ready.set(!accounts.is_empty());
                    list_error.set(None);
                }
                Err(message) => list_error.set(Some(message)),
            }
        });
    });

    let connect_gdrive = {
        let error = error;
        let connect_busy = connect_busy;
        let storage_ready = storage_ready;
        move |state: AppState| {
            let client = state.daemon_client();
            error.set(None);
            connect_busy.set(true);
            spawn(async move {
                let result = match client.submit_command(Command::ConnectAccount {
                    provider: ProviderId::Gdrive,
                    reconnect_account_id: None,
                }) {
                    Ok(handle) => await_terminal_command(&handle).await,
                    Err(e) => {
                        connect_busy.set(false);
                        error.set(Some(format!("cannot connect Google Drive: {e}")));
                        return;
                    }
                };
                connect_busy.set(false);
                match result {
                    Ok(RequestEvent::Completed(_)) => {
                        storage_ready.set(true);
                        state.bump_session();
                    }
                    Ok(RequestEvent::Failed(dto)) => error.set(Some(user_facing_error(&dto))),
                    Ok(_) => error.set(Some("Unexpected connect-account response".to_owned())),
                    Err(message) => error.set(Some(message)),
                }
            });
        }
    };

    let on_create = {
        let error = error;
        let busy = busy;
        move |state: AppState| {
            let p = password.get();
            let c = confirm.get();
            error.set(None);
            if p != c {
                error.set(Some("Passwords do not match".to_owned()));
                return;
            }
            if p.is_empty() {
                error.set(Some("Password cannot be empty".to_owned()));
                return;
            }
            let client = state.daemon_client();
            let mode = if encryption.get() {
                EncryptionMode::Encrypted
            } else {
                EncryptionMode::Plain
            };
            busy.set(true);
            spawn(async move {
                let command = Command::CreateVault {
                    password: SecretString::new(p),
                    encryption_default: mode,
                };
                let result = match client.submit_command(command) {
                    Ok(handle) => await_terminal_command(&handle).await,
                    Err(e) => {
                        busy.set(false);
                        error.set(Some(format!("cannot create vault: {e}")));
                        return;
                    }
                };
                busy.set(false);
                match result {
                    Ok(RequestEvent::Completed(_)) => {
                        state.clear_error();
                        state.bump_session();
                        state.refresh_session();
                    }
                    Ok(RequestEvent::Failed(dto)) => error.set(Some(user_facing_error(&dto))),
                    Ok(_) => error.set(Some("Unexpected create-vault response".to_owned())),
                    Err(message) => error.set(Some(message)),
                }
            });
        }
    };

    view()
        .flex_col()
        .gap_4()
        .w(px(360.0))
        .p_6()
        .bg(move || nsh_base::theme().card)
        .rounded(move || nsh_base::theme().radius)
        .border_1()
        .border_color(move || nsh_base::theme().border)
        .when_some(list_error.get(), |this, message| this.child(error_banner(message)))
        .child(when(
            move || !storage_ready.get(),
            {
                let state = state.clone();
                move || {
                    view()
                        .flex_col()
                        .gap_3()
                        .child(
                            text("Step 1 — Connect storage")
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || nsh_base::theme().foreground),
                        )
                        .child(
                            text("Connect Google Drive so Unifs has cloud storage for your vault.")
                                .text_sm()
                                .text_color(move || nsh_base::theme().muted_foreground),
                        )
                        .when_some(error.get(), |this, message| this.child(error_banner(message)))
                        .child(ui_button(
                            ButtonVariant::Primary,
                            ButtonSize::Medium,
                            move || connect_busy.get(),
                            {
                                let state = state.clone();
                                move || connect_gdrive(state.clone())
                            },
                            text("Connect Google Drive"),
                        ))
                }
            },
        ))
        .child(when(
            move || storage_ready.get(),
            {
                let state = state.clone();
                move || {
                    view()
                        .flex_col()
                        .gap_4()
                        .child(
                            text("Step 2 — Choose a vault password")
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || nsh_base::theme().foreground),
                        )
                        .child(password_input(crate::ui::PasswordInputProps {
                            label: "Password".to_owned(),
                            placeholder: "Enter password".to_owned(),
                            value: password,
                            confirm: true,
                            confirm_value: confirm,
                        }))
                        .child(
                            text("Encryption default for new files")
                                .text_sm()
                                .text_color(move || nsh_base::theme().muted_foreground),
                        )
                        .child(
                            view()
                                .flex_row()
                                .gap_2()
                                .child(encryption_toggle(true, "Encrypted", encryption))
                                .child(encryption_toggle(false, "Plain", encryption)),
                        )
                        .when_some(error.get(), |this, message| this.child(error_banner(message)))
                        .when_some(busy.get().then_some(()), |this, _| {
                            this.child(
                                text("Creating vault…")
                                    .text_sm()
                                    .text_color(move || nsh_base::theme().muted_foreground),
                            )
                        })
                        .child(ui_button(
                            ButtonVariant::Primary,
                            ButtonSize::Medium,
                            move || busy.get(),
                            {
                                let state = state.clone();
                                move || on_create(state.clone())
                            },
                            text("Create Vault"),
                        ))
                }
            },
        ))
}

fn encryption_toggle(
    encrypted: bool,
    label: &'static str,
    selected: Signal<bool>,
) -> impl IntoElement {
    ui_button(
        ButtonVariant::Secondary,
        ButtonSize::Medium,
        || false,
        move || selected.set(encrypted),
        view()
            .flex_row()
            .items_center()
            .gap_2()
            .child(text(label).text_sm())
            .child(
                view()
                    .w(px(16.0))
                    .h(px(16.0))
                    .rounded_full()
                    .bg(move || {
                        if selected.get() == encrypted {
                            nsh_base::theme().primary
                        } else {
                            nsh_base::theme().border
                        }
                    }),
            ),
    )
}
