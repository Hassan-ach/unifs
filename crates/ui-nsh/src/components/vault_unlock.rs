//! `VaultUnlock`: form to unlock an existing vault with a password.

use nsh_core::element::View;
use nsh_core::prelude::*;
use protocol::{Command, SecretString};

use crate::state::AppState;
use crate::ui::{button as ui_button, password_input, ButtonSize, ButtonVariant};

/// Props for [`vault_unlock`].
pub struct VaultUnlockProps {
    pub state: AppState,
}

/// A form to unlock an existing vault.
pub fn vault_unlock(props: VaultUnlockProps) -> View {
    let state = props.state.clone();

    let password = signal(String::new());
    let error = signal(None::<String>);

    let on_unlock = move || {
        let p = password.get();
        error.set(None);
        if p.is_empty() {
            error.set(Some("Password cannot be empty".to_owned()));
            return;
        }
        let client = state.daemon_client();
        let state = state.clone();
        spawn(async move {
            let command = Command::UnlockVault { password: SecretString::new(p) };
            match client.submit_command(command) {
                Ok(handle) => {
                    let receiver = handle.event_receiver();
                    match receiver.recv().await {
                        Ok(event) if event.is_terminal() => match event {
                            protocol::RequestEvent::Completed(_) => {
                                state.set_connected();
                            }
                            protocol::RequestEvent::Failed(error) => {
                                state.set_failed(format!("{:?}", error.code));
                            }
                            _ => {}
                        },
                        Ok(_) => {
                            state.set_failed("unexpected unlock event".to_owned());
                        }
                        Err(_) => {
                            state.set_failed("unlock event stream closed".to_owned());
                        }
                    }
                }
                Err(e) => {
                    state.set_failed(format!("cannot submit unlock: {e}"));
                }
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
                .child(text("Unlock Vault").text_lg().font_weight(FontWeight::SEMIBOLD))
                .child(
                    text("Enter your vault password")
                        .text_sm()
                        .text_color(move || nsh_base::theme().muted_foreground),
                )
                .child(password_input(crate::ui::PasswordInputProps {
                    label: "Password".to_owned(),
                    placeholder: "Enter password".to_owned(),
                    value: password.get(),
                    on_change: Box::new(move |v| password.set(v)),
                    confirm: false,
                }))
                .when_some(error.get(), |this, message| {
                    this.child(
                        view()
                            .p_3()
                            .rounded(move || nsh_base::theme().radius)
                            .bg(move || nsh_base::theme().destructive.opacity(0.1))
                            .border_1()
                            .border_color(move || nsh_base::theme().destructive.opacity(0.5))
                            .child(
                                text(message)
                                    .text_sm()
                                    .text_color(move || nsh_base::theme().destructive),
                            ),
                    )
                })
                .child(ui_button(
                    ButtonVariant::Primary,
                    ButtonSize::Medium,
                    false,
                    on_unlock,
                    text("Unlock"),
                )),
        )
}
