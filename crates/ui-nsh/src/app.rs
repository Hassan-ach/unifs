use nsh_base::{button, theme};
use nsh_core::prelude::*;

use crate::components::connection_status::connection_status;
use crate::state::{AppState, ConnectionStatus};

pub fn app_shell(state: AppState) -> impl IntoElement {
    let status = state.connection_status();
    let error = state.error();

    let client = state.daemon_client();
    let resource_client = client.clone();
    let press_client = client.clone();
    let press_state = state.clone();

    let session_state = resource(
        move || status.get().is_connected().then_some(()),
        move |_unit, _info| {
            let client = resource_client.clone();
            async move {
                match client.query(protocol::Query::GetSessionState) {
                    Ok(handle) => match handle.reply_receiver().recv().await {
                        Ok(protocol::QueryReply::Ok(protocol::QueryResult::SessionState(
                            report,
                        ))) => Ok(report),
                        Ok(protocol::QueryReply::Failed(error_dto)) => {
                            Err(format!("session query failed: {:?}", error_dto.code))
                        }
                        Ok(_) => Err("unexpected session state reply".to_owned()),
                        Err(_) => Err("session query channel closed".to_owned()),
                    },
                    Err(e) => Err(format!("session query failed: {e}")),
                }
            }
        },
    );

    let status_label = move || match status.get() {
        ConnectionStatus::Connected => "Connected".to_owned(),
        ConnectionStatus::Connecting => "Connecting\u{2026}".to_owned(),
        ConnectionStatus::Failed(msg) => format!("Connection failed: {msg}"),
        ConnectionStatus::Disconnected => "Not connected. Click Reconnect to try again.".to_owned(),
    };

    let vault_label = move || match (session_state.get(), session_state.error()) {
        (Some(report), None) => format!(
            "Vault state: {}",
            match report.state {
                protocol::SessionState::NoVault => "No vault".to_owned(),
                protocol::SessionState::Locked => "Locked".to_owned(),
                protocol::SessionState::Unlocked => "Unlocked".to_owned(),
            }
        ),
        (_, Some(err)) => format!("Session state error: {err}"),
        (None, None) if status.get().is_connected() => "Loading session state\u{2026}".to_owned(),
        (None, None) => "\u{2014}".to_owned(),
    };

    let event_key = move |event: &protocol::GlobalEvent| match event {
        protocol::GlobalEvent::VaultUnlocked(ev) => {
            format!("vault-unlocked-{}", ev.vault_id)
        }
        protocol::GlobalEvent::VaultLocked => "vault-locked".to_owned(),
        protocol::GlobalEvent::SyncStateChanged(ev) => {
            format!("sync-state-{:?}", ev.state)
        }
        protocol::GlobalEvent::AccountStatusChanged(ev) => {
            format!("account-status-{:?}", ev.account_id)
        }
        protocol::GlobalEvent::FileFlagged(ev) => {
            format!("file-flagged-{:?}", ev.file_id)
        }
        protocol::GlobalEvent::RecoveryStatusChanged(ev) => {
            format!("recovery-{}/{}", ev.copies_present, ev.copies_total)
        }
        protocol::GlobalEvent::OperationProgress(ev) => {
            format!("operation-progress-{:?}", ev.request_id)
        }
    };

    let event_row = move |event: ReadSignal<protocol::GlobalEvent>, _index| {
        let event_text = move || match event.get() {
            protocol::GlobalEvent::VaultUnlocked(ev) => {
                format!("vault unlocked: {}", ev.vault_id)
            }
            protocol::GlobalEvent::VaultLocked => "vault locked".to_owned(),
            protocol::GlobalEvent::SyncStateChanged(ev) => {
                format!("sync state: {:?}", ev.state)
            }
            protocol::GlobalEvent::AccountStatusChanged(ev) => {
                format!("account {}: {:?}", ev.account_id, ev.status)
            }
            protocol::GlobalEvent::FileFlagged(ev) => {
                format!("file flagged: {:?}", ev.reason)
            }
            protocol::GlobalEvent::RecoveryStatusChanged(ev) => {
                format!("recovery: {}/{}", ev.copies_present, ev.copies_total)
            }
            protocol::GlobalEvent::OperationProgress(ev) => {
                format!("operation {}: {:?}", ev.request_id, ev.kind)
            }
        };
        text(event_text).text_xs().text_color(move || theme().muted_foreground)
    };

    view()
        .flex_1()
        .flex_col()
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .p_4()
                .bg(move || theme().card)
                .border_b_1()
                .border_color(move || theme().border)
                .child(text("Unifs").text_lg().font_weight(FontWeight::SEMIBOLD))
                .child(view().flex_1())
                .child(
                    button()
                        .disabled(move || !status.get().is_connected())
                        .on_press(move || {
                            press_state.set_connecting();
                            let client = press_client.clone();
                            spawn(async move {
                                let _ = client.connect().await;
                            });
                        })
                        .child(text("Reconnect")),
                ),
        )
        .child(
            view()
                .flex_1()
                .p_4()
                .child(connection_status(&state))
                .child(
                    view().mt_4().child(
                        text(status_label).text_base().font_weight(FontWeight::MEDIUM).mt_2(),
                    ),
                )
                .child(view().mt_3().child(
                    text(vault_label).text_sm().text_color(move || theme().muted_foreground),
                ))
                .child(
                    view()
                        .mt_4()
                        .child(
                            text("Daemon events")
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().muted_foreground),
                        )
                        .child(view().mt_2().flex_col().gap_1().child(each(
                            state.events(),
                            event_key,
                            event_row,
                        ))),
                ),
        )
        .when_some(error.get(), move |this, message| {
            this.child(
                view()
                    .mt_4()
                    .p_3()
                    .rounded(move || theme().radius)
                    .bg(move || theme().destructive.opacity(0.1))
                    .border_1()
                    .border_color(move || theme().destructive.opacity(0.5))
                    .child(
                        text(move || format!("Error: {message}"))
                            .text_sm()
                            .text_color(move || theme().destructive),
                    ),
            )
        })
}
