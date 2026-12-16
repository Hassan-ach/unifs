use nsh_core::element::View;
use nsh_core::prelude::*;
use protocol::{Command, RequestEvent, SecretString};
use types::EncryptionMode;

use crate::services::protocol_ui::{await_terminal_command, structured_error};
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

    let on_create = move || {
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
        let state = state.clone();
        let mode = if encryption.get() {
            EncryptionMode::Encrypted
        } else {
            EncryptionMode::Plain
        };
        busy.set(true);
        spawn(async move {
            let command =
                Command::CreateVault { password: SecretString::new(p), encryption_default: mode };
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
                }
                Ok(RequestEvent::Failed(dto)) => {
                    error.set(Some(structured_error(&dto).message()));
                }
                Ok(_) => error.set(Some("Unexpected create-vault response".to_owned())),
                Err(message) => error.set(Some(message)),
            }
        });
    };

    view()
        .flex_1()
        .flex_col()
        .items_center()
        .justify_center()
        .bg(move || nsh_base::theme().background)
        .text_color(move || nsh_base::theme().foreground)
        .child(
            view()
                .flex_col()
                .gap_4()
                .w(px(320.0))
                .p_6()
                .bg(move || nsh_base::theme().card)
                .rounded(move || nsh_base::theme().radius)
                .border_1()
                .border_color(move || nsh_base::theme().border)
                .child(text("Create Vault").text_lg().font_weight(FontWeight::SEMIBOLD))
                .child(
                    text("Set a password to encrypt your vault")
                        .text_sm()
                        .text_color(move || nsh_base::theme().muted_foreground),
                )
                .child(password_input(crate::ui::PasswordInputProps {
                    label: "Password".to_owned(),
                    placeholder: "Enter password".to_owned(),
                    value: password.get(),
                    on_change: Box::new(move |v| password.set(v)),
                    confirm: true,
                    confirm_value: confirm.get(),
                    on_confirm_change: Box::new(move |v| confirm.set(v)),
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
                    busy.get(),
                    on_create,
                    text("Create Vault"),
                )),
        )
}

fn encryption_toggle(
    encrypted: bool,
    label: &'static str,
    selected: Signal<bool>,
) -> impl IntoElement {
    ui_button(
        ButtonVariant::Secondary,
        ButtonSize::Medium,
        false,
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