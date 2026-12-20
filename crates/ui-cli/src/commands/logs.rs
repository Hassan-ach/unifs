use std::time::Duration;

use protocol::{CoreHandle, LogLevel, LogLine, QueryResult};

use crate::backend;

const QUERY_TIMEOUT: Duration = Duration::from_secs(10);

pub fn handle(
    core: &CoreHandle,
    limit: u32,
    level: Option<LogLevel>,
    grep: Option<String>,
) -> Result<(), String> {
    let handle =
        backend::query_logs(core, limit, level, grep).map_err(|error| error.to_string())?;
    let result = backend::wait_for_query_result(&handle, QUERY_TIMEOUT)
        .map_err(|failure| failure.describe("logs query timed out"))?;
    print_query_result(result)
}

fn print_query_result(result: QueryResult) -> Result<(), String> {
    match result {
        QueryResult::Logs(list) => {
            if list.lines.is_empty() {
                println!("(no log lines)");
            }
            for line in &list.lines {
                println!("{}", format_line(line));
            }
        }
        _ => {
            eprintln!("unifs: unexpected query result");
        }
    }
    Ok(())
}

fn format_line(line: &LogLine) -> String {
    let mut text = format!(
        "{}  {}  {}  {}",
        line.timestamp,
        level_label(line.level),
        line.target,
        line.message
    );
    for (key, value) in &line.fields {
        text.push_str(&format!("  {key}={value}"));
    }
    text
}

fn level_label(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Trace => "TRACE",
        LogLevel::Debug => "DEBUG",
        LogLevel::Info => "INFO",
        LogLevel::Warn => "WARN",
        LogLevel::Error => "ERROR",
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn line(fields: BTreeMap<String, String>) -> LogLine {
        LogLine {
            timestamp: "2026-12-20T10:00:00Z".to_owned(),
            level: LogLevel::Warn,
            target: "unifsd::sync".to_owned(),
            message: "sync retried".to_owned(),
            fields,
        }
    }

    #[test]
    fn format_line_renders_every_column() {
        let mut fields = BTreeMap::new();
        fields.insert("attempt".to_owned(), "2".to_owned());
        fields.insert("request_id".to_owned(), "req-1".to_owned());
        assert_eq!(
            format_line(&line(fields)),
            "2026-12-20T10:00:00Z  WARN  unifsd::sync  sync retried  attempt=2  request_id=req-1"
        );
    }

    #[test]
    fn format_line_omits_the_tail_without_fields() {
        assert_eq!(
            format_line(&line(BTreeMap::new())),
            "2026-12-20T10:00:00Z  WARN  unifsd::sync  sync retried"
        );
    }
}
