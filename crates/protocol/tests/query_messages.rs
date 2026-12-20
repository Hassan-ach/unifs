#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::collections::BTreeMap;

use common::{decoded, round_trip};
use protocol::{
    AccountList, AccountSummary, AccountUsage, CommandKind, FileDetail, FlagReason, FolderListing,
    JournalEntrySummary, JournalKind, JournalList, JournalState, LogLevel, LogLine, LogList,
    MediaSummary, NodeSummary, OperationKind, OperationList, OperationState, OperationSummary,
    Progress, ProgressUnit, Query, QueryResult, RecoveryStatusReport, ResolvedPath, SearchResults,
    SessionState, SessionStateReport, SettingsSnapshot, StorageStatsReport, Thumbnail,
};
use types::{
    AccountId, AccountRole, AccountStatus, AppHash, EncryptionMode, KeyVersion, NodeId, NodeKind,
    NodeStatus, ProviderChecksumAlg, ProviderHash, ProviderId, RequestId, Timestamp,
};

fn node_id() -> NodeId {
    NodeId::parse_str("22222222-2222-4222-8222-222222222222").unwrap()
}

fn parent_id() -> NodeId {
    NodeId::parse_str("55555555-5555-4555-8555-555555555555").unwrap()
}

fn account_id() -> AccountId {
    AccountId::parse_str("11111111-1111-4111-8111-111111111111").unwrap()
}

fn request_id() -> RequestId {
    RequestId::parse_str("44444444-4444-4444-8444-444444444444").unwrap()
}

fn node() -> NodeSummary {
    NodeSummary {
        node_id: node_id(),
        parent_id: Some(parent_id()),
        kind: NodeKind::File,
        name: "Holiday.jpg".to_owned(),
        size_bytes: Some(4096),
        stored_size_bytes: Some(4096),
        encryption_mode: Some(EncryptionMode::Encrypted),
        status: NodeStatus::Complete,
        part_count: 2,
        has_thumbnail: true,
    }
}

fn account() -> AccountSummary {
    AccountSummary {
        account_id: account_id(),
        provider: ProviderId::Gdrive,
        display_identifier: "person@example.com".to_owned(),
        status: AccountStatus::Active,
        role: AccountRole::Master,
        total_capacity_bytes: Some(100_000),
        used_capacity_bytes: Some(25_000),
    }
}

fn progress() -> Progress {
    Progress { completed: 25, total: Some(100), unit: ProgressUnit::Bytes }
}

fn file_detail() -> FileDetail {
    FileDetail {
        node: node(),
        mime_type: Some("image/jpeg".to_owned()),
        key_version: Some(KeyVersion(1)),
        provider_hash: Some(ProviderHash {
            algorithm: ProviderChecksumAlg::Md5,
            digest: vec![7; 16],
        }),
        app_hash: Some(AppHash { digest: vec![9; 32] }),
        flagged_reason: Some(FlagReason::ProviderChecksumMismatch),
        media: Some(MediaSummary {
            width_pixels: Some(160),
            height_pixels: Some(120),
            duration_ms: None,
        }),
    }
}

fn query_samples() -> Vec<Query> {
    vec![
        Query::ListFolder { parent_id: parent_id() },
        Query::GetFile { file_id: node_id() },
        Query::ResolvePath { path: vec!["Photos".to_owned(), "notes.txt".to_owned()] },
        Query::Search { text: "holiday".to_owned(), limit: Some(50) },
        Query::ListAccounts,
        Query::GetStorageStats,
        Query::GetRecoveryStatus,
        Query::GetSettings,
        Query::GetOperations,
        Query::GetSessionState,
        Query::GetThumbnail { node_id: node_id() },
        Query::ListJournal {
            limit: Some(5),
            kind: Some(JournalKind::Upload),
            state: Some(JournalState::Pending),
        },
        Query::ListJournal { limit: None, kind: None, state: None },
        Query::GetLogs {
            limit: Some(50),
            level: Some(LogLevel::Warn),
            contains: Some("recovery".to_owned()),
        },
        Query::GetLogs { limit: None, level: None, contains: None },
    ]
}

fn result_samples() -> Vec<QueryResult> {
    vec![
        QueryResult::FolderListing(FolderListing { parent_id: parent_id(), entries: vec![node()] }),
        QueryResult::File(file_detail()),
        QueryResult::ResolvedPath(ResolvedPath { node_id: node_id() }),
        QueryResult::SearchResults(SearchResults {
            text: "holiday".to_owned(),
            matches: vec![node()],
        }),
        QueryResult::Accounts(AccountList { accounts: vec![account()] }),
        QueryResult::StorageStats(StorageStatsReport {
            total_capacity_bytes: 100_000,
            used_capacity_bytes: 25_000,
            available_bytes: 75_000,
            accounts: vec![AccountUsage {
                account_id: account_id(),
                total_capacity_bytes: Some(100_000),
                used_capacity_bytes: 25_000,
                reserved_bytes: 1_000,
            }],
        }),
        QueryResult::RecoveryStatus(RecoveryStatusReport {
            copies_present: 5,
            copies_total: 5,
            acknowledged: false,
        }),
        QueryResult::Settings(SettingsSnapshot {
            encryption_default: EncryptionMode::Plain,
            password_at_launch: true,
            warnings: vec!["sync.poll_interval: support.config.out_of_range".to_owned()],
        }),
        QueryResult::Operations(OperationList {
            operations: vec![OperationSummary {
                request_id: request_id(),
                kind: OperationKind::UploadFiles,
                state: OperationState::Running,
                progress: progress(),
            }],
        }),
        QueryResult::SessionState(SessionStateReport { state: SessionState::Unlocked }),
        QueryResult::Thumbnail(Thumbnail { node_id: node_id(), image: Some(vec![0xFF, 0xD8]) }),
        QueryResult::Journal(JournalList {
            entries: vec![JournalEntrySummary {
                operation_id: request_id(),
                kind: JournalKind::Upload,
                state: JournalState::Applied,
                created_at: Timestamp { unix_ms: 1_700_000_000_000 },
                updated_at: Timestamp { unix_ms: 1_700_000_001_000 },
                payload_state: Some("vault_committed".to_owned()),
                payload_bytes: 4096,
            }],
        }),
        QueryResult::Logs(LogList {
            lines: vec![LogLine {
                timestamp: "2026-12-20T10:00:00.000000Z".to_owned(),
                level: LogLevel::Warn,
                target: "unifsd::recovery".to_owned(),
                message: "upload recovery finished".to_owned(),
                fields: BTreeMap::from([("request_id".to_owned(), "abc".to_owned())]),
            }],
        }),
    ]
}

#[test]
fn log_levels_order_from_trace_to_error() {
    assert!(LogLevel::Trace < LogLevel::Debug);
    assert!(LogLevel::Debug < LogLevel::Info);
    assert!(LogLevel::Info < LogLevel::Warn);
    assert!(LogLevel::Warn < LogLevel::Error);
    assert_eq!(LogLevel::parse("WARN"), Some(LogLevel::Warn));
    assert_eq!(LogLevel::parse("error"), Some(LogLevel::Error));
    assert_eq!(LogLevel::parse("verbose"), None);
}

#[test]
fn every_query_round_trips() {
    for query in query_samples() {
        round_trip(&query);
    }
}

#[test]
fn query_encoding_uses_the_query_tag() {
    let query = Query::Search { text: "holiday".to_owned(), limit: None };
    let mut bytes = Vec::new();
    ciborium::into_writer(&query, &mut bytes).unwrap();
    let value: ciborium::Value = ciborium::from_reader(bytes.as_slice()).unwrap();
    let map = value.as_map().unwrap();
    let tag_key = ciborium::Value::Text("query".to_owned());
    let tag_value =
        map.iter().find(|(key, _)| key == &tag_key).map(|(_, value)| value.clone()).unwrap();
    assert_eq!(tag_value, ciborium::Value::Text("Search".to_owned()));
}

#[test]
fn every_query_result_round_trips() {
    for result in result_samples() {
        round_trip(&result);
    }
}

#[test]
fn settings_without_the_warnings_field_decode_with_empty_warnings() {
    let legacy = ciborium::Value::Map(vec![
        (
            ciborium::Value::Text("encryption_default".to_owned()),
            ciborium::Value::Text("plain".to_owned()),
        ),
        (ciborium::Value::Text("password_at_launch".to_owned()), ciborium::Value::Bool(false)),
    ]);
    let mut bytes = Vec::new();
    ciborium::into_writer(&legacy, &mut bytes).unwrap();
    let decoded: SettingsSnapshot = ciborium::from_reader(bytes.as_slice()).unwrap();
    assert_eq!(decoded.encryption_default, EncryptionMode::Plain);
    assert!(!decoded.password_at_launch);
    assert!(decoded.warnings.is_empty());
}

#[test]
fn search_result_preserves_the_original_text_and_matches() {
    let result = QueryResult::SearchResults(SearchResults {
        text: "holiday".to_owned(),
        matches: vec![node()],
    });
    let restored: QueryResult = decoded(&result);
    match restored {
        QueryResult::SearchResults(SearchResults { text, matches }) => {
            assert_eq!(text, "holiday");
            assert_eq!(matches, vec![node()]);
        }
        other => panic!("unexpected result {other:?}"),
    }
}

#[test]
fn file_detail_preserves_hashes_media_and_flag_reason() {
    let detail = file_detail();
    let restored: FileDetail = decoded(&detail);
    assert_eq!(restored, detail);
    assert_eq!(restored.key_version, Some(KeyVersion(1)));
    assert_eq!(restored.flagged_reason, Some(FlagReason::ProviderChecksumMismatch));
}

#[test]
fn storage_stats_preserve_per_account_usage() {
    let result = QueryResult::StorageStats(StorageStatsReport {
        total_capacity_bytes: 100_000,
        used_capacity_bytes: 25_000,
        available_bytes: 75_000,
        accounts: vec![AccountUsage {
            account_id: account_id(),
            total_capacity_bytes: Some(100_000),
            used_capacity_bytes: 25_000,
            reserved_bytes: 1_000,
        }],
    });
    let restored: QueryResult = decoded(&result);
    match restored {
        QueryResult::StorageStats(stats) => {
            assert_eq!(stats.available_bytes, 75_000);
            assert_eq!(stats.accounts.len(), 1);
            let usage = stats.accounts.first().unwrap();
            assert_eq!(usage.reserved_bytes, 1_000);
        }
        other => panic!("unexpected result {other:?}"),
    }
}

#[test]
fn operation_kind_mirrors_every_command_kind() {
    let pairs = [
        (CommandKind::ConnectAccount, OperationKind::ConnectAccount),
        (CommandKind::DisconnectAccount, OperationKind::DisconnectAccount),
        (CommandKind::RemoveAccount, OperationKind::RemoveAccount),
        (CommandKind::CreateVault, OperationKind::CreateVault),
        (CommandKind::UnlockVault, OperationKind::UnlockVault),
        (CommandKind::UnlockWithRecoveryKey, OperationKind::UnlockWithRecoveryKey),
        (CommandKind::ChangePassword, OperationKind::ChangePassword),
        (CommandKind::RegenerateRecoveryKeys, OperationKind::RegenerateRecoveryKeys),
        (CommandKind::ConfirmRecoveryKeysSaved, OperationKind::ConfirmRecoveryKeysSaved),
        (CommandKind::RotateVaultKey, OperationKind::RotateVaultKey),
        (CommandKind::UploadFiles, OperationKind::UploadFiles),
        (CommandKind::DownloadFile, OperationKind::DownloadFile),
        (CommandKind::CreateFolder, OperationKind::CreateFolder),
        (CommandKind::Rename, OperationKind::Rename),
        (CommandKind::Move, OperationKind::Move),
        (CommandKind::Delete, OperationKind::Delete),
        (CommandKind::SetEncryptionDefault, OperationKind::SetEncryptionDefault),
        (CommandKind::CancelOperation, OperationKind::CancelOperation),
    ];
    for (command, operation) in pairs {
        assert_eq!(OperationKind::from(command), operation);
    }
}

#[test]
fn operation_summary_carries_progress_and_state() {
    let summary = OperationSummary {
        request_id: request_id(),
        kind: OperationKind::DownloadFile,
        state: OperationState::Completed,
        progress: Progress { completed: 100, total: Some(100), unit: ProgressUnit::Steps },
    };
    let restored: OperationSummary = decoded(&summary);
    assert_eq!(restored, summary);
    assert_eq!(restored.progress.total, Some(100));
}
