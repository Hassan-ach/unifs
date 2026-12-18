use std::time::Duration;

use protocol::Query;

use super::harness::{build_daemon_core, connect_and_unlock, next_test_dir, wait_for_query_result};

#[test]
fn failed_query_replies_are_reported_as_errors_not_timeouts() {
    let data_dir = next_test_dir();
    let core = build_daemon_core(data_dir);
    connect_and_unlock(&core, "test-password-123");

    let handle =
        core.query(Query::Search { text: "x".to_owned(), limit: Some(0) }).expect("search query");
    let failure = wait_for_query_result(&handle, Duration::from_secs(5)).expect_err("failed reply");

    let message = failure.describe("search query timed out");
    assert!(message.contains("app.query.limit"), "unexpected message: {message}");
    assert!(
        !message.contains("timed out"),
        "a failed reply must not be reported as a timeout: {message}"
    );
}
