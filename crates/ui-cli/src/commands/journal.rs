use std::time::Duration;

use protocol::{CoreHandle, JournalEntrySummary, JournalKind, JournalState, QueryResult};
use time::{format_description::FormatItem, macros::format_description, OffsetDateTime};

use crate::backend;
use crate::commands::require_unlocked_vault;

const QUERY_TIMEOUT: Duration = Duration::from_secs(10);
const SHORT_ID_LEN: usize = 8;
const TIME_FORMAT: &[FormatItem<'static>] =
    format_description!("[year]-[month]-[day] [hour]:[minute]:[second]");

pub fn handle(
    core: &CoreHandle,
    limit: u32,
    kind: Option<JournalKind>,
    state: Option<JournalState>,
) -> Result<(), String> {
    require_unlocked_vault(core)?;
    let handle =
        backend::query_journal(core, limit, kind, state).map_err(|error| error.to_string())?;
    let result = backend::wait_for_query_result(&handle, QUERY_TIMEOUT).map_err(|failure| {
        failure.describe(
            "journal query timed out. Make sure the vault is unlocked (run 'unifs-cli session state' to check).",
        )
    })?;
    print_query_result(result)
}

fn print_query_result(result: QueryResult) -> Result<(), String> {
    match result {
        QueryResult::Journal(list) => {
            if list.entries.is_empty() {
                println!("(no journal entries)");
            }
            for entry in &list.entries {
                println!("{}", format_entry(entry));
            }
        }
        _ => {
            eprintln!("unifs: unexpected query result");
        }
    }
    Ok(())
}

fn format_entry(entry: &JournalEntrySummary) -> String {
    format!(
        "{}  {:?}  {:?}  {}  {}  {}",
        format_time(entry.created_at),
        entry.state,
        entry.kind,
        short_id(entry.operation_id),
        entry.payload_state.as_deref().unwrap_or("-"),
        entry.payload_bytes
    )
}

fn format_time(timestamp: types::Timestamp) -> String {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(timestamp.unix_ms) * 1_000_000)
        .ok()
        .and_then(|time| time.format(TIME_FORMAT).ok())
        .unwrap_or_else(|| timestamp.unix_ms.to_string())
}

fn short_id(id: types::RequestId) -> String {
    id.to_string().chars().take(SHORT_ID_LEN).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(payload_state: Option<&str>) -> JournalEntrySummary {
        JournalEntrySummary {
            operation_id: types::RequestId::parse_str("1234abcd-0000-0000-0000-000000000000")
                .expect("id"),
            kind: JournalKind::Upload,
            state: JournalState::Pending,
            created_at: types::Timestamp { unix_ms: 1_700_000_000_123 },
            updated_at: types::Timestamp { unix_ms: 1_700_000_000_123 },
            payload_state: payload_state.map(str::to_owned),
            payload_bytes: 42,
        }
    }

    #[test]
    fn format_entry_renders_every_column() {
        assert_eq!(
            format_entry(&entry(Some("uploading"))),
            "2023-11-14 22:13:20  Pending  Upload  1234abcd  uploading  42"
        );
    }

    #[test]
    fn format_entry_marks_an_absent_payload_state() {
        assert_eq!(
            format_entry(&entry(None)),
            "2023-11-14 22:13:20  Pending  Upload  1234abcd  -  42"
        );
    }

    #[test]
    fn format_time_falls_back_to_unix_millis_out_of_range() {
        assert_eq!(format_time(types::Timestamp { unix_ms: i64::MIN }), i64::MIN.to_string());
    }
}
