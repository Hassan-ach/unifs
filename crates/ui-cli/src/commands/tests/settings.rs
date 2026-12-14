use std::time::Duration;

use protocol::{CommandResult, Query, QueryResult, RequestEvent};
use uuid::Uuid;

use crate::backend;

use super::harness::{
    build_daemon_core, connect_and_unlock, next_test_dir, wait_for_command_terminal,
    wait_for_query_result,
};

#[test]
fn settings_storage_recovery() {
    let data_dir = next_test_dir();
    let core = build_daemon_core(data_dir.clone());
    connect_and_unlock(&core, "test-password-123");

    let handle = core.query(Query::GetSettings).expect("get settings query");
    let result = wait_for_query_result(&handle, Duration::from_secs(10)).expect("query reply");
    let initial_mode = match result {
        QueryResult::Settings(settings) => settings.encryption_default,
        _ => panic!("expected Settings result, got {result:?}"),
    };

    let next = match initial_mode {
        types::EncryptionMode::Encrypted => types::EncryptionMode::Plain,
        types::EncryptionMode::Plain => types::EncryptionMode::Encrypted,
    };
    let handle =
        backend::submit_set_encryption_default(&core.core, next).expect("set encryption submit");
    let event =
        wait_for_command_terminal(&handle, Duration::from_secs(5)).expect("set encryption event");
    assert!(
        matches!(event, RequestEvent::Completed(CommandResult::EncryptionDefaultSet { mode }) if mode == next),
        "set encryption failed: {event:?}"
    );

    let handle = core.query(Query::GetSettings).expect("get settings query");
    let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
    match result {
        QueryResult::Settings(settings) => {
            assert_eq!(settings.encryption_default, next);
        }
        _ => panic!("expected Settings result, got {result:?}"),
    }

    let handle = core.query(Query::GetStorageStats).expect("storage stats query");
    let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
    match result {
        QueryResult::StorageStats(stats) => {
            assert!(stats.total_capacity_bytes > 0);
            assert!(stats.available_bytes <= stats.total_capacity_bytes);
        }
        _ => panic!("expected StorageStats result, got {result:?}"),
    }

    let handle = core.query(Query::GetRecoveryStatus).expect("recovery query");
    let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
    match result {
        QueryResult::RecoveryStatus(status) => {
            assert!(status.copies_total > 0);
        }
        _ => panic!("expected RecoveryStatus result, got {result:?}"),
    }
}

#[test]
fn operations_and_cancel() {
    let data_dir = next_test_dir();
    let core = build_daemon_core(data_dir.clone());
    connect_and_unlock(&core, "test-password-123");

    let handle = core.query(Query::GetOperations).expect("operations query");
    let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("query reply");
    match result {
        QueryResult::Operations(list) => {
            let _ = list.operations;
        }
        _ => panic!("expected Operations result, got {result:?}"),
    }

    let fake_id = types::RequestId::from_uuid(Uuid::nil());
    let handle = backend::submit_cancel_operation(&core.core, fake_id).expect("cancel submit");
    let event = wait_for_command_terminal(&handle, Duration::from_secs(5)).expect("cancel event");
    assert!(
        matches!(event, RequestEvent::Completed(_) | RequestEvent::Failed(_)),
        "unexpected cancel event: {event:?}"
    );
}
