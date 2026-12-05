use super::*;

#[tokio::test]
async fn the_master_account_cannot_be_disconnected() {
    let harness = common::build_harness();
    let connected = harness.submit_and_wait(connect_command()).await;
    let master_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness.submit_and_wait(create_command()).await;

    let events =
        harness.submit_and_wait(Command::DisconnectAccount { account_id: master_id }).await;
    let error = common::failed(&events);
    assert_eq!(error.code.as_str(), "app.account.master_disconnect_forbidden");
    assert_eq!(error.kind, types::ErrorKind::Conflict);

    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    let master = accounts.iter().find(|account| account.account_id == master_id).expect("master");
    assert_eq!(master.status, types::AccountStatus::Active);
    assert_eq!(master.role, types::AccountRole::Master);
}
