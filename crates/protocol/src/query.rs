use serde::{Deserialize, Serialize};
use types::NodeId;

use crate::dto::{
    AccountSummary, FileDetail, JournalKind, JournalList, JournalState, LogLevel, LogList,
    NodeSummary, OperationList, OperationListDetailed, RecoveryStatusReport, SessionStateReport,
    SettingsSnapshot, StorageStatsReport,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "query", content = "payload")]
pub enum Query {
    ListFolder { parent_id: NodeId },
    GetFile { file_id: NodeId },
    ResolvePath { path: Vec<String> },
    Search { text: String, limit: Option<u32> },
    ListAccounts,
    GetStorageStats,
    GetRecoveryStatus,
    GetSettings,
    GetOperations,
    GetSessionState,
    GetThumbnail { node_id: NodeId },
    ListOperationsDetailed,
    ListJournal { limit: Option<u32>, kind: Option<JournalKind>, state: Option<JournalState> },
    GetLogs { limit: Option<u32>, level: Option<LogLevel>, contains: Option<String> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderListing {
    pub parent_id: NodeId,
    pub entries: Vec<NodeSummary>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchResults {
    pub text: String,
    pub matches: Vec<NodeSummary>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountList {
    pub accounts: Vec<AccountSummary>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thumbnail {
    pub node_id: NodeId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedPath {
    pub node_id: NodeId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reply", content = "payload")]
pub enum QueryResult {
    FolderListing(FolderListing),
    File(FileDetail),
    ResolvedPath(ResolvedPath),
    SearchResults(SearchResults),
    Accounts(AccountList),
    StorageStats(StorageStatsReport),
    RecoveryStatus(RecoveryStatusReport),
    Settings(SettingsSnapshot),
    Operations(OperationList),
    OperationsDetailed(OperationListDetailed),
    SessionState(SessionStateReport),
    Thumbnail(Thumbnail),
    Journal(JournalList),
    Logs(LogList),
}
