//! `VaultCreate`: form to create a new vault with password and encryption default.

use nsh_core::element::View;
use nsh_core::prelude::*;

use crate::state::AppState;
use crate::ui::{button as ui_button, password_input, ButtonSize, ButtonVariant};

/// Props for [`vault_create`].
pub struct VaultCreateProps {
    pub state: AppState,
}

/// A form to create a new vault.
pub fn vault_create(props: VaultCreateProps) -> View {
    let state = props.state.clone();

    let password = signal(String::new());
    let confirm = signal(String::new());
    let encryption = signal(true); // true = encrypted, false = plain
    let error = signal(None::<String>);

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
        // TODO: submit CreateVault command via DaemonClient when command submission is wired
        state.set_failed("Vault creation not yet wired to daemon command".to_owned());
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
                }))
                .child(
                    text("Encryption default")
                        .text_sm()
                        .text_color(move || nsh_base::theme().muted_foreground),
                )
                .child(
                    view()
                        .flex_row()
                        .gap_2()
                        .child(encryption_toggle(true, "Encrypted".to_owned(), encryption))
                        .child(encryption_toggle(false, "Plain".to_owned(), encryption)),
                )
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
                    on_create,
                    text("Create Vault"),
                )),
        )
}

fn encryption_toggle(encrypted: bool, label: String, selected: Signal<bool>) -> impl IntoElement {
    let is_selected = selected.get() == encrypted;
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .p_2()
        .rounded(move || nsh_base::theme().radius)
        .bg(if is_selected {
            move || nsh_base::theme().primary.opacity(0.1)
        } else {
            move || nsh_base::theme().background
        })
        .border_1()
        .border_color(if is_selected {
            move || nsh_base::theme().primary
        } else {
            move || nsh_base::theme().border
        })
        .child(text(label).text_sm())
        .child(view().w(px(16.0)).h(px(16.0)).rounded_full().bg(if is_selected {
            move || nsh_base::theme().primary
        } else {
            move || nsh_base::theme().background
        }))
}
