use nsh_base::theme;
use nsh_core::element::View;
use nsh_core::prelude::*;
use protocol::{GlobalEvent, QueryReply, QueryResult, SessionState};

use crate::components::connection_dialog::connection_dialog;
use crate::components::connection_status::connection_status;
use crate::components::vault_create::vault_create;
use crate::components::vault_unlock::vault_unlock;
use crate::services::daemon::DaemonClient;
use crate::state::AppState;
use crate::ui::{button as ui_button, ButtonSize, ButtonVariant};

pub fn app_shell(state: AppState) -> impl IntoElement {
    let status = state.connection_status();
    let error = state.error();
    let session = session_resource(&state);

    let state_header = state.clone();
    let state_body = state.clone();
    let state_dialog = state.clone();
    let state_create = state.clone();
    let state_unlock = state.clone();

    let connect = move || {
        let client = state.daemon_client();
        let s = state.clone();
        spawn(async move {
            s.set_connecting();
            match client.connect().await {
                Ok(()) => s.set_connected(),
                Err(e) => s.set_failed(e.to_string()),
            }
        });
    };

    let header = move || {
        let is_connected = status.get().is_connected();
        view()
            .flex_row()
            .items_center()
            .gap_3()
            .p_4()
            .bg(move || theme().card)
            .border_b_1()
            .border_color(move || theme().border)
            .child(text("Unifs").text_lg().font_weight(FontWeight::SEMIBOLD))
            .child(connection_status(&state_header))
            .child(view().flex_1())
            .child(ui_button(
                ButtonVariant::Primary,
                ButtonSize::Medium,
                is_connected,
                connect,
                text("Reconnect"),
            ))
    };

    let body = move || {
        view()
            .flex_1()
            .flex_col()
            .gap_3()
            .p_4()
            .child(
                view()
                    .p_3()
                    .rounded(move || theme().radius)
                    .bg(move || theme().muted)
                    .child(text("Vault").text_sm()),
            )
            .when_some(error.get(), |this, message| this.child(error_note(message)))
            .child(events_section(state_body.events()))
    };

    let disconnected_content = move || -> View {
        connection_dialog(crate::components::connection_dialog::ConnectionDialogProps {
            state: state_dialog,
        })
    };

    view()
        .flex_1()
        .flex_col()
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .child(header())
        .child(if status.get().is_connected() {
            match session.get() {
                Some(report) => match report.state {
                    SessionState::NoVault => {
                        vault_create(crate::components::vault_create::VaultCreateProps {
                            state: state_create,
                        })
                    }
                    SessionState::Locked => {
                        vault_unlock(crate::components::vault_unlock::VaultUnlockProps {
                            state: state_unlock,
                        })
                    }
                    SessionState::Unlocked => body(),
                },
                None => body(),
            }
        } else {
            disconnected_content()
        })
}

fn session_resource(state: &AppState) -> Resource<protocol::SessionStateReport, String> {
    let status = state.connection_status();
    let client = state.daemon_client();
    resource(
        move || status.get().is_connected().then_some(()),
        move |_unit, _info| {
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
        Ok(QueryReply::Failed(error)) => Err(format!("session query failed: {:?}", error.code)),
        Ok(_) => Err("unexpected session state reply".to_owned()),
        Err(_) => Err("session query channel closed".to_owned()),
    }
}

fn event_text(event: &GlobalEvent) -> String {
    match event {
        GlobalEvent::VaultUnlocked(ev) => format!("vault unlocked: {}", ev.vault_id),
        GlobalEvent::VaultLocked => "vault locked".to_owned(),
        GlobalEvent::SyncStateChanged(ev) => format!("sync state: {:?}", ev.state),
        GlobalEvent::AccountStatusChanged(ev) => {
            format!("account {}: {:?}", ev.account_id, ev.status)
        }
        GlobalEvent::FileFlagged(ev) => format!("file flagged: {:?}", ev.reason),
        GlobalEvent::RecoveryStatusChanged(ev) => {
            format!("recovery: {}/{}", ev.copies_present, ev.copies_total)
        }
        GlobalEvent::OperationProgress(ev) => {
            format!("operation {}: {:?}", ev.request_id, ev.kind)
        }
    }
}

fn events_section(events: Signal<Vec<GlobalEvent>>) -> impl IntoElement {
    view()
        .flex_col()
        .gap_1()
        .child(
            text("Daemon events")
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().muted_foreground),
        )
        .child(view().flex_col().gap_1().child(each(events, event_text, |event, _index| {
            text(move || event_text(&event.get()))
                .text_xs()
                .text_color(move || theme().muted_foreground)
        })))
}

fn error_note(message: String) -> impl IntoElement {
    view()
        .p_3()
        .rounded(move || theme().radius)
        .bg(move || theme().destructive.opacity(0.1))
        .border_1()
        .border_color(move || theme().destructive.opacity(0.5))
        .child(text(message).text_sm().text_color(move || theme().destructive))
}
