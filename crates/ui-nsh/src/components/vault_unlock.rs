use nsh_core::element::View;
use nsh_core::prelude::*;
use protocol::{Command, RequestEvent, SecretString};

use crate::services::protocol_ui::{await_terminal_command, user_facing_error};
use crate::state::AppState;
use crate::ui::{button as ui_button, error_banner, password_input, ButtonSize, ButtonVariant};

pub struct VaultUnlockProps {
    pub state: AppState,
}

pub fn vault_unlock(props: VaultUnlockProps) -> View {
    let state = props.state.clone();

    let password = signal(String::new());
    let recovery_key = signal(String::new());
    let recovery_new_password = signal(String::new());
    let unused_confirm = signal(String::new());
    let error = signal(None::<String>);
    let busy = signal(false);

    let state_unlock = state.clone();
    let on_unlock = move || {
        let p = password.get();
        error.set(None);
        if p.is_empty() {
            error.set(Some("Password cannot be empty".to_owned()));
            return;
        }
        let client = state_unlock.daemon_client();
        let state = state_unlock.clone();
        busy.set(true);
        spawn(async move {
            let command = Command::UnlockVault { password: SecretString::new(p) };
            let result = match client.submit_command(command) {
                Ok(handle) => await_terminal_command(&handle).await,
                Err(e) => {
                    busy.set(false);
                    error.set(Some(format!("cannot submit unlock: {e}")));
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
                Ok(_) => error.set(Some("Unexpected unlock response".to_owned())),
                Err(message) => error.set(Some(message)),
            }
        });
    };

    let on_recovery_unlock = {
        let state = state.clone();
        let error = error;
        let busy = busy;
        move || {
            let key = recovery_key.get();
            let new_password = recovery_new_password.get();
            error.set(None);
            if key.is_empty() || new_password.is_empty() {
                error.set(Some("Recovery key and new password are required".to_owned()));
                return;
            }
            let client = state.daemon_client();
            let state = state.clone();
            busy.set(true);
            spawn(async move {
                let command = Command::UnlockWithRecoveryKey {
                    recovery_key: SecretString::new(key),
                    new_password: SecretString::new(new_password),
                };
                let result = match client.submit_command(command) {
                    Ok(handle) => await_terminal_command(&handle).await,
                    Err(e) => {
                        busy.set(false);
                        error.set(Some(format!("cannot submit recovery unlock: {e}")));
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
                    Ok(_) => error.set(Some("Unexpected recovery unlock response".to_owned())),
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
        .child(password_input(crate::ui::PasswordInputProps {
            label: "Password".to_owned(),
            placeholder: "Enter password".to_owned(),
            value: password,
            confirm: false,
            confirm_value: unused_confirm,
        }))
                .when_some(error.get(), |this, message| this.child(error_banner(message)))
                .when_some(busy.get().then_some(()), |this, _| {
                    this.child(
                        text("Unlocking…")
                            .text_sm()
                            .text_color(move || nsh_base::theme().muted_foreground),
                    )
                })
        .child(ui_button(
            ButtonVariant::Primary,
            ButtonSize::Medium,
            move || busy.get(),
            on_unlock,
            text("UnlockVault"),
        ))
        .child(
            view()
                .flex_col()
                .gap_3()
                .pt_2()
                .border_t_1()
                .border_color(move || nsh_base::theme().border)
                .child(
                    text("UnlockWithRecoveryKey")
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || nsh_base::theme().foreground),
                )
                .child(password_input(crate::ui::PasswordInputProps {
                    label: "Recovery key".to_owned(),
                    placeholder: "Recovery key".to_owned(),
                    value: recovery_key,
                    confirm: false,
                    confirm_value: unused_confirm,
                }))
                .child(password_input(crate::ui::PasswordInputProps {
                    label: "New vault password".to_owned(),
                    placeholder: "New password".to_owned(),
                    value: recovery_new_password,
                    confirm: false,
                    confirm_value: unused_confirm,
                }))
                .child(ui_button(
                    ButtonVariant::Secondary,
                    ButtonSize::Medium,
                    move || busy.get(),
                    on_recovery_unlock,
                    text("Unlock with recovery key"),
                )),
        )
}