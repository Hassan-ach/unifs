#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use protocol::{
    Command, CommandEnvelope, ErrorCode, Query, QueryReply, QueryResult, RequestEvent, SessionState,
};
use types::{EncryptionMode, RequestId};

#[tokio::test]
async fn bridged_handle_reports_no_vault_session_state() {
    let (socket, _app, server_handle) = common::spawn_server(Some("test-token".to_owned())).await;
    let client = ipc::Client::connect(&socket, Some("test-token")).await.expect("connect");
    let core = client.handle();

    let query_handle = core.query(Query::GetSessionState).expect("query");
    let reply = query_handle.reply_receiver().recv().await.expect("reply channel");
    server_handle.abort();

    match reply {
        QueryReply::Ok(QueryResult::SessionState(report)) => {
            assert_eq!(report.state, SessionState::NoVault);
        }
        other => panic!("unexpected query reply: {other:?}"),
    }
}

#[tokio::test]
async fn bridged_handle_submits_command_and_receives_terminal_event() {
    let (socket, _app, server_handle) = common::spawn_server(Some("test-token".to_owned())).await;
    let client = ipc::Client::connect(&socket, Some("test-token")).await.expect("connect");
    let core = client.handle();

    let request_id = RequestId::parse_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").unwrap();
    let envelope = CommandEnvelope::new(
        request_id,
        Command::SetEncryptionDefault { mode: EncryptionMode::Plain },
    );
    let command_handle = core.submit(envelope).expect("submit");

    let mut terminal = None;
    while terminal.is_none() {
        match command_handle.event_receiver().recv().await {
            Ok(event) => {
                if event.is_terminal() {
                    terminal = Some(event);
                }
            }
            Err(_) => panic!("request event stream closed"),
        }
    }
    server_handle.abort();

    match terminal.expect("terminal event") {
        RequestEvent::Failed(error) => {
            assert_eq!(error.code, ErrorCode::new("app.vault.locked").expect("error code"));
        }
        other => panic!("unexpected terminal event: {other:?}"),
    }
}
