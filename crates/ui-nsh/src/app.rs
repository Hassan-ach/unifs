use nsh_base::theme;
use nsh_core::prelude::*;
use protocol::SessionState;

use crate::components::accounts::accounts;
use crate::components::connection_status::connection_status;
use crate::components::file_browser::file_browser;
use crate::components::operations::operations;
use crate::components::settings::settings;
use crate::components::vault_create::vault_create;
use crate::components::vault_unlock::vault_unlock;
use crate::state::{AppState, ConnectionStatus};
use crate::ui::{
    button as ui_button, error_banner, error_notice, page_frame, tab_bar, tab_item, ButtonSize,
    ButtonVariant,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum UnlockedTab {
    Files,
    Accounts,
    Settings,
    Operations,
}

pub fn app_shell(state: AppState) -> impl IntoElement {
    let status = state.connection_status();
    let user_error = state.error();
    let tab = signal(UnlockedTab::Files);

    let state_header = state.clone();
    let header = move || {
        let connected = status.get().is_connected();
        let failed = matches!(status.get(), ConnectionStatus::Failed(_));
        view()
            .flex_col()
            .gap_2()
            .p_4()
            .bg(move || theme().card)
            .border_b_1()
            .border_color(move || theme().border)
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(
                        text("Unifs")
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().foreground),
                    )
                    .child(connection_status(&state_header))
                    .child(view().flex_1())
                    .child(when(
                        move || connected,
                        {
                            let state = state_header.clone();
                            move || {
                                ui_button(
                                    ButtonVariant::Secondary,
                                    ButtonSize::Medium,
                                    || false,
                                    {
                                        let state = state.clone();
                                        move || state.bump_session()
                                    },
                                    text("Refresh status"),
                                )
                            }
                        },
                    ))
                    .child(when(
                        move || failed,
                        {
                            let state = state_header.clone();
                            move || {
                                ui_button(
                                    ButtonVariant::Secondary,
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
                                )
                            }
                        },
                    )),
            )
            .child(error_notice(user_error))
    };

    let state_body = state.clone();
    view()
        .flex_1()
        .flex_col()
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .child(header())
        .child(main_stage(state_body, tab))
}

fn main_stage(state: AppState, tab: Signal<UnlockedTab>) -> impl IntoElement {
    let status = state.connection_status();
    let session_error = state.session_error();
    let session_loading = state.session_loading();
    let session_report = state.session_report();

    view().flex_1().flex_col().child(when(
        move || matches!(status.get(), ConnectionStatus::Connecting),
        || {
            page_frame::centered_stage(
                "Connecting",
                "Starting a session with the Unifs daemon on this computer.",
                text("Please wait…").text_sm().text_color(move || theme().muted_foreground),
            )
        },
    )).child(when(
        move || matches!(status.get(), ConnectionStatus::Disconnected),
        || {
            page_frame::centered_stage(
                "Starting",
                "Preparing a connection to the Unifs daemon on this computer.",
                text("Please wait…").text_sm().text_color(move || theme().muted_foreground),
            )
        },
    )).child(when(
        move || matches!(status.get(), ConnectionStatus::Failed(_)),
        {
            let state = state.clone();
            move || {
                let message = user_error_for_connection(&state);
                page_frame::centered_stage(
                    "Cannot reach the daemon",
                    "The desktop app could not connect automatically. \
                     Fix the issue below, then try again.",
                    view()
                        .flex_col()
                        .gap_3()
                        .w(px(420.0))
                        .child(error_banner(message))
                        .child(ui_button(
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
                        )),
                )
            }
        },
    )).child(when(
        move || status.get().is_connected(),
        {
            let state = state.clone();
            move || {
                view().flex_1().flex_col().child(when(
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
                )).child(when(
                    move || !session_loading.get() && session_error.get().is_some(),
                    {
                        let state = state.clone();
                        move || {
                            let message = session_error
                                .get()
                                .unwrap_or_else(|| "Unknown error".to_owned());
                            let state = state.clone();
                            page_frame::centered_stage(
                                "Cannot read vault status",
                                "Fix the problem below, then refresh.",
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
                                        text("Refresh status"),
                                    )),
                            )
                        }
                    },
                )).child(when(
                    move || {
                        !session_loading.get()
                            && session_error.get().is_none()
                            && session_report.get().is_none()
                    },
                    || {
                        page_frame::centered_stage(
                            "Waiting for session",
                            "No session data yet. Refresh to query the daemon again.",
                            text("Tap “Refresh status” in the bar above.")
                                .text_sm()
                                .text_color(move || theme().muted_foreground),
                        )
                    },
                )).child(when(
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
                                vault_create(crate::components::vault_create::VaultCreateProps {
                                    state: state.clone(),
                                }),
                            )
                        }
                    },
                )).child(when(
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
                                vault_unlock(crate::components::vault_unlock::VaultUnlockProps {
                                    state: state.clone(),
                                }),
                            )
                        }
                    },
                )).child(when(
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
        },
    ))
}

fn unlocked_shell(state: AppState, tab: Signal<UnlockedTab>) -> impl IntoElement {
    view()
        .flex_1()
        .flex_col()
        .min_h(px(0.0))
        .child(
            view()
                .flex_col()
                .gap_2()
                .px_4()
                .pt_4()
                .pb_3()
                .border_b_1()
                .border_color(move || theme().border)
                .child(
                    text("Vault")
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(
                    tab_bar("Workspace")
                        .child(tab_item(tab, UnlockedTab::Files, "Files"))
                        .child(tab_item(tab, UnlockedTab::Accounts, "Accounts"))
                        .child(tab_item(tab, UnlockedTab::Settings, "Settings"))
                        .child(tab_item(tab, UnlockedTab::Operations, "Operations")),
                ),
        )
        .child(unlocked_tab_content(tab, state))
}

fn unlocked_tab_content(tab: Signal<UnlockedTab>, state: AppState) -> impl IntoElement {
    let files = state.clone();
    let accounts_state = state.clone();
    let settings_state = state.clone();
    let operations_state = state;
    view()
        .flex_1()
        .flex_col()
        .min_h(px(0.0))
        .child(when(
            move || tab.get() == UnlockedTab::Files,
            {
                let files = files.clone();
                move || {
                    view().flex_1().min_h(px(0.0)).child(file_browser(
                        crate::components::file_browser::FileBrowserProps { state: files.clone() },
                    ))
                }
            },
        ))
        .child(when(
            move || tab.get() == UnlockedTab::Accounts,
            {
                let accounts_state = accounts_state.clone();
                move || {
                    view().flex_1().min_h(px(0.0)).child(accounts(
                        crate::components::accounts::AccountsProps {
                            state: accounts_state.clone(),
                        },
                    ))
                }
            },
        ))
        .child(when(
            move || tab.get() == UnlockedTab::Settings,
            {
                let settings_state = settings_state.clone();
                move || {
                    view().flex_1().min_h(px(0.0)).child(settings(
                        crate::components::settings::SettingsProps {
                            state: settings_state.clone(),
                        },
                    ))
                }
            },
        ))
        .child(when(
            move || tab.get() == UnlockedTab::Operations,
            {
                let operations_state = operations_state.clone();
                move || {
                    view().flex_1().min_h(px(0.0)).child(operations(
                        crate::components::operations::OperationsProps {
                            state: operations_state.clone(),
                        },
                    ))
                }
            },
        ))
}

fn user_error_for_connection(state: &AppState) -> String {
    state
        .error()
        .get()
        .unwrap_or_else(|| "Connection failed.".to_owned())
}
