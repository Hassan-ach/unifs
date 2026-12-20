use std::time::Duration;

use protocol::{JournalKind, JournalState, QueryResult};

use crate::backend;
use crate::cli::{Commands, VaultAction};
use crate::commands::run_subcommand;

use super::harness::{build_daemon_core, connect_and_unlock, next_test_dir, wait_for_query_result};

#[test]
fn journal_command_lists_and_filters_entries() {
    let core = build_daemon_core(next_test_dir());
    connect_and_unlock(&core, "test-password-123");

    run_subcommand(
        &core.core,
        Commands::Vault {
            action: VaultAction::RotateKey { password: "test-password-123".to_owned() },
        },
    )
    .expect("rotate vault key");

    let handle = backend::query_journal(&core.core, 10, None, None).expect("journal query");
    let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("journal reply");
    match result {
        QueryResult::Journal(list) => {
            assert!(!list.entries.is_empty(), "expected entries after a vault key rotation");
            assert!(
                list.entries.iter().any(|entry| entry.kind == JournalKind::VaultKeyRotation),
                "expected a vault key rotation entry, got {:?}",
                list.entries
            );
        }
        other => panic!("expected Journal result, got {other:?}"),
    }

    run_subcommand(
        &core.core,
        Commands::Journal {
            limit: 5,
            kind: Some(JournalKind::VaultKeyRotation),
            state: Some(JournalState::Applied),
        },
    )
    .expect("filtered journal command");
}

#[test]
fn journal_command_reports_daemon_query_errors() {
    let core = build_daemon_core(next_test_dir());
    connect_and_unlock(&core, "test-password-123");

    let error = run_subcommand(&core.core, Commands::Journal { limit: 0, kind: None, state: None })
        .expect_err("zero limit must fail");
    assert!(error.contains("app.query.limit"), "unexpected error: {error}");
}
