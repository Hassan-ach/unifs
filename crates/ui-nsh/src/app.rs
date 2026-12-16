use nsh_base::theme;
use nsh_core::prelude::*;
use protocol::{QueryReply, QueryResult, SessionState};

use crate::components::accounts::accounts;
use crate::components::connection_dialog::connection_dialog;
use crate::components::connection_status::connection_status;
use crate::components::file_browser::file_browser;
use crate::components::operations::operations;
use crate::components::settings::settings;
use crate::components::vault_create::vault_create;
use crate::components::vault_unlock::vault_unlock;
use crate::services::daemon::DaemonClient;
use crate::state::AppState;
use crate::ui::{button as ui_button, error_banner, ButtonSize, ButtonVariant};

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
    let session = session_resource(&state);
    let tab = signal(UnlockedTab::Files);

    let state_header = state.clone();
    let header = move || {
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
                    .child(ui_button(
                        ButtonVariant::Secondary,
                        ButtonSize::Medium,
                        false,
                        {
                            let state = state_header.clone();
                            move || {
                                state.clear_error();
                                state.connect();
                            }
                        },
                        text("Reconnect"),
                    )),
            )
            .when_some(user_error.get(), |this, message| this.child(error_banner(message)))
    };

    let state_body = state.clone();
    let state_dialog = state.clone();
    view()
        .flex_1()
        .flex_col()
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .child(header())
        .child(when(
            move || status.get().is_connected(),
            move || {
                view()
                    .flex_1()
                    .flex_col()
                    .when_some(session.error(), |this, message| this.child(error_banner(message)))
                    .when_some(session.get(), |this, report| match report.state {
                        SessionState::NoVault => this.child(vault_create(
                            crate::components::vault_create::VaultCreateProps {
                                state: state_body.clone(),
                            },
                        )),
                        SessionState::Locked => this.child(vault_unlock(
                            crate::components::vault_unlock::VaultUnlockProps {
                                state: state_body.clone(),
                            },
                        )),
                        SessionState::Unlocked => {
                            this.child(unlocked_shell(state_body.clone(), tab))
                        }
                    })
                    .child(when(
                        move || session.get().is_none() && session.error().is_none(),
                        move || {
                            view().flex_1().items_center().justify_center().child(
                                text("Loading session…")
                                    .text_sm()
                                    .text_color(move || theme().muted_foreground),
                            )
                        },
                    ))
            },
        ))
        .child(when(
            move || !status.get().is_connected(),
            move || {
                connection_dialog(crate::components::connection_dialog::ConnectionDialogProps {
                    state: state_dialog.clone(),
                })
            },
        ))
}

fn unlocked_shell(state: AppState, tab: Signal<UnlockedTab>) -> impl IntoElement {
    let state_files = state.clone();
    let state_accounts = state.clone();
    let state_settings = state.clone();
    let state_operations = state.clone();
    view()
        .flex_1()
        .flex_col()
        .child(
            view()
                .flex_row()
                .gap_2()
                .p_3()
                .border_b_1()
                .border_color(move || theme().border)
                .child(tab_button(tab, UnlockedTab::Files, "Files"))
                .child(tab_button(tab, UnlockedTab::Accounts, "Accounts"))
                .child(tab_button(tab, UnlockedTab::Settings, "Settings"))
                .child(tab_button(tab, UnlockedTab::Operations, "Operations")),
        )
        .child(unlocked_tab_content(
            tab,
            state_files,
            state_accounts,
            state_settings,
            state_operations,
        ))
}

fn unlocked_tab_content(
    tab: Signal<UnlockedTab>,
    state_files: AppState,
    state_accounts: AppState,
    state_settings: AppState,
    state_operations: AppState,
) -> impl IntoElement {
    view().flex_1().child(when(
        move || tab.get() == UnlockedTab::Files,
        move || {
            file_browser(crate::components::file_browser::FileBrowserProps {
                state: state_files.clone(),
            })
        },
    )).child(when(
        move || tab.get() == UnlockedTab::Accounts,
        move || {
            accounts(crate::components::accounts::AccountsProps { state: state_accounts.clone() })
        },
    )).child(when(
        move || tab.get() == UnlockedTab::Settings,
        move || {
            settings(crate::components::settings::SettingsProps { state: state_settings.clone() })
        },
    )).child(when(
        move || tab.get() == UnlockedTab::Operations,
        move || {
            operations(crate::components::operations::OperationsProps {
                state: state_operations.clone(),
            })
        },
    ))
}

fn tab_button(tab: Signal<UnlockedTab>, target: UnlockedTab, label: &'static str) -> impl IntoElement {
    use nsh_base::{button as base_button, theme};
    base_button()
        .px(px(12.0))
        .py(px(8.0))
        .rounded(move || theme().radius)
        .bg(move || {
            if tab.get() == target {
                theme().primary.opacity(0.12)
            } else {
                theme().background
            }
        })
        .on_press(move || tab.set(target))
        .child(
            text(label).text_sm().text_color(move || {
                if tab.get() == target {
                    theme().primary
                } else {
                    theme().muted_foreground
                }
            }),
        )
}

fn session_resource(state: &AppState) -> Resource<protocol::SessionStateReport, String> {
    let status = state.connection_status();
    let epoch = state.session_epoch();
    let client = state.daemon_client();
    resource(
        move || {
            let connected = status.get().is_connected();
            let epoch = epoch.get();
            connected.then_some(epoch)
        },
        move |_epoch, _info| {
            let client = client.clone();
            async move { fetch_session(&client).await }
        },
    )
}

async fn fetch_session(client: &DaemonClient) -> Result<protocol::SessionStateReport, String> {
    let handle = client
        .query(protocol::Query::GetSessionState)
        .map_err(|e| format!("session query failed: {e}"))?;
    match handle.reply_receiver().recv().await {
        Ok(QueryReply::Ok(QueryResult::SessionState(report))) => Ok(report),
        Ok(QueryReply::Failed(error)) => {
            Err(crate::services::protocol_ui::structured_error(&error).message())
        }
        Ok(_) => Err("unexpected session state reply".to_owned()),
        Err(_) => Err("session query channel closed".to_owned()),
    }
}