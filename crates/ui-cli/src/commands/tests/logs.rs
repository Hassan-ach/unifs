use std::time::Duration;

use protocol::{LogLevel, QueryResult};

use crate::backend;
use crate::cli::Commands;
use crate::commands::run_subcommand;

use super::harness::{build_daemon_core, next_test_dir, wait_for_query_result};

const LOG_FILE: &str = concat!(
    r#"{"timestamp":"2026-12-20T10:00:00Z","level":"INFO","target":"unifsd::sync","message":"sync started","fields":{"request_id":"req-1"}}"#,
    "\n",
    r#"{"timestamp":"2026-12-20T10:00:01Z","level":"WARN","target":"unifsd::recovery","message":"recovery retried","fields":{}}"#,
    "\n",
    r#"{"timestamp":"2026-12-20T10:00:02Z","level":"ERROR","target":"unifsd::sync","message":"sync failed","fields":{"code":"app.sync"}}"#,
    "\n",
);

#[test]
fn logs_command_lists_newest_first_and_filters_without_a_vault() {
    let data_dir = next_test_dir();
    let core = build_daemon_core(data_dir.clone());
    let log_dir = data_dir.join("logs");
    std::fs::create_dir_all(&log_dir).expect("create log dir");
    std::fs::write(log_dir.join("unifsd.jsonl"), LOG_FILE).expect("write log file");

    let handle = backend::query_logs(&core.core, 10, None, None).expect("logs query");
    let result = wait_for_query_result(&handle, Duration::from_secs(5)).expect("logs reply");
    match result {
        QueryResult::Logs(list) => {
            let messages: Vec<_> = list.lines.iter().map(|line| line.message.as_str()).collect();
            assert_eq!(messages, vec!["sync failed", "recovery retried", "sync started"]);
            let newest = list.lines.first().expect("newest line");
            assert_eq!(newest.level, LogLevel::Error);
            assert_eq!(newest.fields.get("code").map(String::as_str), Some("app.sync"));
        }
        other => panic!("expected Logs result, got {other:?}"),
    }

    run_subcommand(
        &core.core,
        Commands::Logs { limit: 10, level: Some(LogLevel::Warn), grep: None },
    )
    .expect("logs with minimum level");
    run_subcommand(
        &core.core,
        Commands::Logs { limit: 10, level: None, grep: Some("recovery".to_owned()) },
    )
    .expect("logs with grep");
}
