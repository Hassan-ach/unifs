use std::time::Duration;

use protocol::{Query, QueryResult};
use types::ProviderId;

use super::harness::{build_daemon_core, connect_account, next_test_dir, wait_for_query_result};

#[test]
fn connect_account_and_list_accounts() {
    let data_dir = next_test_dir();
    let core = build_daemon_core(data_dir.clone());

    connect_account(&core);

    let handle = core.query(Query::ListAccounts).expect("list accounts query");
    let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
    match result {
        QueryResult::Accounts(list) => {
            assert!(!list.accounts.is_empty(), "expected at least one account");
            assert!(
                list.accounts.iter().any(|a| a.provider == ProviderId::Local),
                "expected a local provider account, got {:?}",
                list.accounts
            );
        }
        _ => panic!("expected Accounts result, got {result:?}"),
    }
}
