use std::time::Duration;

use protocol::{Query, QueryResult, SessionState};

use super::harness::{
    build_daemon_core, connect_and_unlock_checked, next_test_dir, wait_for_query_result,
};

#[test]
fn session_starts_as_no_vault() {
    let data_dir = next_test_dir();
    let core = build_daemon_core(data_dir.clone());
    let handle = core.query(Query::GetSessionState).expect("session query");
    let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
    match result {
        QueryResult::SessionState(report) => {
            assert_eq!(report.state, SessionState::NoVault);
        }
        _ => panic!("expected SessionState result, got {result:?}"),
    }
}

#[test]
fn create_and_unlock_vault() {
    let data_dir = next_test_dir();
    let core = build_daemon_core(data_dir.clone());

    let handle = core.query(Query::GetSessionState).expect("session query");
    let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
    assert!(matches!(result, QueryResult::SessionState(ref r) if r.state == SessionState::NoVault));

    connect_and_unlock_checked(&core, "test-password-123");

    let handle = core.query(Query::GetSessionState).expect("session query");
    let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
    match result {
        QueryResult::SessionState(report) => {
            assert_eq!(report.state, SessionState::Unlocked);
        }
        _ => panic!("expected SessionState result, got {result:?}"),
    }
}
