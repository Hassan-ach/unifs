use crate::components::vault_create::{vault_create, VaultCreateProps};
use crate::components::vault_unlock::{vault_unlock, VaultUnlockProps};
use crate::state::{AppState, ConnectionStatus};
use crate::ui::theme;
use crate::ui::{button as ui_button, error_banner, page_frame, ButtonSize, ButtonVariant};
use nsh_core::prelude::*;
use protocol::SessionState;

use super::workspace::{unlocked_shell, UnlockedTab};

pub fn main_stage(state: AppState, tab: Signal<UnlockedTab>) -> impl IntoElement {
    let status = state.connection_status();
    let session_error = state.session_error();
    let session_loading = state.session_loading();
    let session_report = state.session_report();

    view()
        .flex_1()
        .flex_col()
        .child(when(
            move || matches!(status.get(), ConnectionStatus::Connecting),
            || {
                page_frame::centered_stage(
                    "Connecting",
                    "Starting a session with the Unifs daemon on this computer.",
                    text("Please wait…").text_sm().text_color(move || theme().muted_foreground),
                )
            },
        ))
        .child(when(
            move || matches!(status.get(), ConnectionStatus::Disconnected),
            || {
                page_frame::centered_stage(
                    "Starting",
                    "Preparing a connection to the Unifs daemon on this computer.",
                    text("Please wait…").text_sm().text_color(move || theme().muted_foreground),
                )
            },
        ))
        .child(when(move || matches!(status.get(), ConnectionStatus::Failed(_)), {
            let state = state.clone();
            move || {
                let message = user_error_for_connection(&state);
                page_frame::centered_stage(
                    "Cannot reach the daemon",
                    "The desktop app could not connect automatically. \
                     Fix the issue below, then try again.",
                    view().flex_col().gap_3().w(px(420.0)).child(error_banner(message)).child(
                        ui_button(
                            ButtonVariant::Primary,
                            ButtonSize::Medium,
                            || false,
                            {
                                let state = state.clone();
                                move || {
                                    state.clear_error();
                                    state.reconnect();
                                }
                            },
                            text("Try again"),
                        ),
                    ),
                )
            }
        }))
        .child(when(move || status.get().is_connected(), {
            let state = state.clone();
            move || {
                view()
                    .flex_1()
                    .flex_col()
                    .child(when(
                        move || session_loading.get(),
                        || {
                            page_frame::centered_stage(
                                "Checking your vault",
                                "Reading session state from the daemon.",
                                text("Loading…")
                                    .text_sm()
                                    .text_color(move || theme().muted_foreground),
                            )
                        },
                    ))
                    .child(when(move || !session_loading.get() && session_error.get().is_some(), {
                        let state = state.clone();
                        move || {
                            let message =
                                session_error.get().unwrap_or_else(|| "Unknown error".to_owned());
                            let state = state.clone();
                            page_frame::centered_stage(
                                "Cannot read vault status",
                                "Fix the problem below, then try again.",
                                view()
                                    .flex_col()
                                    .gap_3()
                                    .w(px(360.0))
                                    .child(error_banner(message))
                                    .child(ui_button(
                                        ButtonVariant::Primary,
                                        ButtonSize::Medium,
                                        || false,
                                        move || state.bump_session(),
                                        text("Try again"),
                                    )),
                            )
                        }
                    }))
                    .child(when(
                        move || {
                            !session_loading.get()
                                && session_error.get().is_none()
                                && session_report.get().is_none()
                        },
                        || {
                            page_frame::centered_stage(
                                "Waiting for session",
                                "Reading session state from the daemon.",
                                text("Please wait…")
                                    .text_sm()
                                    .text_color(move || theme().muted_foreground),
                            )
                        },
                    ))
                    .child(when(
                        move || {
                            !session_loading.get()
                                && session_error.get().is_none()
                                && session_report
                                    .get()
                                    .is_some_and(|r| r.state == SessionState::NoVault)
                        },
                        {
                            let state = state.clone();
                            move || {
                                page_frame::centered_stage(
                                    "Create your vault",
                                    "This is step one. Choose a password — you will need it \
                                 whenever you unlock Unifs on this device.",
                                    vault_create(VaultCreateProps { state: state.clone() }),
                                )
                            }
                        },
                    ))
                    .child(when(
                        move || {
                            !session_loading.get()
                                && session_error.get().is_none()
                                && session_report
                                    .get()
                                    .is_some_and(|r| r.state == SessionState::Locked)
                        },
                        {
                            let state = state.clone();
                            move || {
                                page_frame::centered_stage(
                                    "Unlock your vault",
                                    "Enter the password you chose when you created the vault.",
                                    vault_unlock(VaultUnlockProps { state: state.clone() }),
                                )
                            }
                        },
                    ))
                    .child(when(
                        move || {
                            !session_loading.get()
                                && session_error.get().is_none()
                                && session_report
                                    .get()
                                    .is_some_and(|r| r.state == SessionState::Unlocked)
                        },
                        {
                            let state = state.clone();
                            move || unlocked_shell(state.clone(), tab)
                        },
                    ))
            }
        }))
}

fn user_error_for_connection(state: &AppState) -> String {
    state.error().get().unwrap_or_else(|| "Connection failed.".to_owned())
}
