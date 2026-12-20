use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use protocol::{LogLevel, LogLine, LogList, QueryResult};
use serde::Deserialize;

use super::source::QuerySource;
use crate::error::AppError;

const DEFAULT_LOG_LIMIT: u32 = 50;
const MAX_LOG_LIMIT: u32 = 1000;
const MAX_LOG_READ_BYTES: u64 = 4 * 1024 * 1024;
const LOG_FILE_STEM: &str = "unifsd";
const LOG_FILE_EXTENSION: &str = "jsonl";

#[derive(Deserialize)]
struct LogRecord {
    timestamp: String,
    level: String,
    target: String,
    #[serde(default)]
    fields: BTreeMap<String, serde_json::Value>,
}

pub(crate) fn get_logs<S: QuerySource>(
    source: &S,
    limit: Option<u32>,
    level: Option<LogLevel>,
    contains: Option<&str>,
) -> Result<QueryResult, AppError> {
    let limit = limit.unwrap_or(DEFAULT_LOG_LIMIT);
    if limit == 0 || limit > MAX_LOG_LIMIT {
        return Err(AppError::QueryLimit);
    }
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let mut lines = Vec::new();
    let mut remaining = MAX_LOG_READ_BYTES;
    for path in log_paths(source.log_dir()) {
        if lines.len() >= limit || remaining == 0 {
            break;
        }
        let Some(bytes) = read_tail(&path, remaining) else {
            continue;
        };
        remaining = remaining.saturating_sub(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
        let wanted = limit - lines.len();
        lines.extend(
            bytes
                .split(|byte| *byte == b'\n')
                .rev()
                .filter_map(|line| parse_line(line, level, contains))
                .take(wanted),
        );
    }
    Ok(QueryResult::Logs(LogList { lines }))
}

fn log_paths(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut indexed: Vec<(u32, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            rotation_index(&path).map(|index| (index, path))
        })
        .collect();
    indexed.sort_by_key(|(index, _)| *index);
    indexed.into_iter().map(|(_, path)| path).collect()
}

fn rotation_index(path: &Path) -> Option<u32> {
    let name = path.file_name()?.to_str()?;
    let rest = name.strip_prefix(LOG_FILE_STEM)?.strip_prefix('.')?;
    match rest.strip_suffix(LOG_FILE_EXTENSION) {
        Some("") => Some(0),
        Some(index) => index.strip_suffix('.')?.parse().ok(),
        None => None,
    }
}

fn read_tail(path: &Path, budget: u64) -> Option<Vec<u8>> {
    let mut file = std::fs::File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    let take = length.min(budget);
    if take == 0 {
        return Some(Vec::new());
    }
    let start = length - take;
    let from = start.saturating_sub(1);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut bytes = Vec::new();
    file.take(length - from).read_to_end(&mut bytes).ok()?;
    if from < start {
        let newline = bytes.iter().position(|byte| *byte == b'\n')?;
        bytes.drain(..=newline);
    }
    Some(bytes)
}

fn parse_line(line: &[u8], level: Option<LogLevel>, contains: Option<&str>) -> Option<LogLine> {
    let text = std::str::from_utf8(line).ok()?.trim();
    if text.is_empty() {
        return None;
    }
    let record: LogRecord = serde_json::from_str(text).ok()?;
    let parsed = LogLevel::parse(&record.level)?;
    if level.is_some_and(|minimum| parsed < minimum) {
        return None;
    }
    let mut fields = record.fields;
    let message = fields.remove("message").map(|value| field_text(&value)).unwrap_or_default();
    if contains.is_some_and(|needle| !record_matches(needle, &message, &record.target, &fields)) {
        return None;
    }
    Some(LogLine {
        timestamp: record.timestamp,
        level: parsed,
        target: record.target,
        message,
        fields: fields.into_iter().map(|(key, value)| (key, field_text(&value))).collect(),
    })
}

fn record_matches(
    needle: &str,
    message: &str,
    target: &str,
    fields: &BTreeMap<String, serde_json::Value>,
) -> bool {
    message.contains(needle)
        || target.contains(needle)
        || fields.values().any(|value| field_text(value).contains(needle))
}

fn field_text(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}
