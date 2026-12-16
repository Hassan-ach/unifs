use nsh_base::theme;
use nsh_core::element::View;
use nsh_core::prelude::*;
use protocol::{GlobalEvent, QueryReply, QueryResult, SessionState};

use crate::components::connection_dialog::connection_dialog;
use crate::components::connection_status::connection_status;
use crate::services::daemon::DaemonClient;
use crate::state::AppState;
use crate::ui::{button as ui_button, ButtonSize, ButtonVariant};

pub fn app_shell(state: AppState) -> impl IntoElement {
    let status = state.connection_status();
    let error = state.error();
    let session = session_resource(&state);

    let vault = move || match (session.get(), session.error()) {
        (Some(report), _) => format!("Vault: {}", session_label(report.state)),
        (None, Some(message)) => format!("Vault: {message}"),
        (None, None) if status.get().is_connected() => "Vault: loading\u{2026}".to_owned(),
        (None, None) => "Vault: \u{2014}".to_owned(),
    };

    let reconnect_state = state.clone();

    let is_connected = status.get().is_connected();
    let connect = move || reconnect_state.connect();

    let state_header = state.clone();
    let header = move || {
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

    let state_body = state.clone();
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
                    .child(text(vault).text_sm()),
            )
            .when_some(error.get(), |this, message| this.child(error_note(message)))
            .child(events_section(state_body.events()))
    };

    let connected_content = move || -> View { view().child(header()).child(body()) };

    let disconnected_content = move || -> View {
        connection_dialog(crate::components::connection_dialog::ConnectionDialogProps {
            state: state.clone(),
        })
    };

    view()
        .flex_1()
        .flex_col()
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .child(if status.get().is_connected() {
            connected_content()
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

fn session_label(state: SessionState) -> &'static str {
    match state {
        SessionState::NoVault => "no vault",
        SessionState::Locked => "locked",
        SessionState::Unlocked => "unlocked",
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
