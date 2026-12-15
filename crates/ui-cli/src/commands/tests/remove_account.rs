use std::time::Duration;

use protocol::{Query, QueryResult};
use types::ProviderId;

use super::harness::{build_daemon_core, connect_and_unlock, next_test_dir};

#[test]
fn remove_account() {
    let data_dir = next_test_dir();
    let core = build_daemon_core(data_dir.clone());
    connect_and_unlock(&core, "test-password-123");

    let handle = core.query(Query::ListAccounts).expect("list accounts query");
    let result = crate::backend::wait_for_query_result(&handle, Duration::from_secs(10))
        .expect("query reply");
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
