use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use types::{
    AccountId, AccountRole, AccountStatus, AppHash, EncryptionMode, KeyVersion, NodeId, NodeKind,
    NodeStatus, ProviderHash, ProviderId, RequestId, Timestamp,
};

use crate::command::CommandKind;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeSummary {
    pub node_id: NodeId,
    pub parent_id: Option<NodeId>,
    pub kind: NodeKind,
    pub name: String,
    pub size_bytes: Option<u64>,
    pub stored_size_bytes: Option<u64>,
    pub encryption_mode: Option<EncryptionMode>,
    pub status: NodeStatus,
    pub part_count: u32,
    pub has_thumbnail: bool,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSummary {
    pub account_id: AccountId,
    pub provider: ProviderId,
    pub display_identifier: String,
    pub status: AccountStatus,
    pub role: AccountRole,
    pub total_capacity_bytes: Option<u64>,
    pub used_capacity_bytes: Option<u64>,
}

impl fmt::Debug for AccountSummary {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AccountSummary")
            .field("account_id", &self.account_id)
            .field("provider", &self.provider)
            .field("display_identifier", &"[redacted]")
            .field("status", &self.status)
            .field("role", &self.role)
            .field("total_capacity_bytes", &self.total_capacity_bytes)
            .field("used_capacity_bytes", &self.used_capacity_bytes)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SessionState {
    NoVault,
    Locked,
    Unlocked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionStateReport {
    pub state: SessionState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaSummary {
    pub width_pixels: Option<u32>,
    pub height_pixels: Option<u32>,
    pub duration_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FlagReason {
    ProviderChecksumMismatch,
    ProviderSizeMismatch,
    ProviderModified,
    ProviderObjectMissing,
    AppChecksumMismatch,
    AuthenticationFailed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDetail {
    pub node: NodeSummary,
    pub mime_type: Option<String>,
    pub key_version: Option<KeyVersion>,
    pub provider_hash: Option<ProviderHash>,
    pub app_hash: Option<AppHash>,
    pub flagged_reason: Option<FlagReason>,
    pub media: Option<MediaSummary>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountUsage {
    pub account_id: AccountId,
    pub total_capacity_bytes: Option<u64>,
    pub used_capacity_bytes: u64,
    pub reserved_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageStatsReport {
    pub total_capacity_bytes: u64,
    pub used_capacity_bytes: u64,
    pub available_bytes: u64,
    pub accounts: Vec<AccountUsage>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryStatusReport {
    pub copies_present: u8,
    pub copies_total: u8,
    #[serde(default)]
    pub acknowledged: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsSnapshot {
    pub encryption_default: EncryptionMode,
    pub password_at_launch: bool,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProgressUnit {
    Bytes,
    Items,
    Steps,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub completed: u64,
    pub total: Option<u64>,
    pub unit: ProgressUnit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OperationKind {
    ConnectAccount,
    DisconnectAccount,
    RemoveAccount,
    CreateVault,
    UnlockVault,
    UnlockWithRecoveryKey,
    ChangePassword,
    RegenerateRecoveryKeys,
    ConfirmRecoveryKeysSaved,
    AcknowledgeRecoveryKeys,
    RotateVaultKey,
    UploadFiles,
    DownloadFile,
    CreateFolder,
    Rename,
    Move,
    Delete,
    SetEncryptionDefault,
    CancelOperation,
    LabelOperation,
}

impl From<CommandKind> for OperationKind {
    fn from(kind: CommandKind) -> Self {
        match kind {
            CommandKind::ConnectAccount => Self::ConnectAccount,
            CommandKind::DisconnectAccount => Self::DisconnectAccount,
            CommandKind::RemoveAccount => Self::RemoveAccount,
            CommandKind::CreateVault => Self::CreateVault,
            CommandKind::UnlockVault => Self::UnlockVault,
            CommandKind::UnlockWithRecoveryKey => Self::UnlockWithRecoveryKey,
            CommandKind::ChangePassword => Self::ChangePassword,
            CommandKind::RegenerateRecoveryKeys => Self::RegenerateRecoveryKeys,
            CommandKind::ConfirmRecoveryKeysSaved => Self::ConfirmRecoveryKeysSaved,
            CommandKind::AcknowledgeRecoveryKeys => Self::AcknowledgeRecoveryKeys,
            CommandKind::RotateVaultKey => Self::RotateVaultKey,
            CommandKind::UploadFiles => Self::UploadFiles,
            CommandKind::DownloadFile => Self::DownloadFile,
            CommandKind::CreateFolder => Self::CreateFolder,
            CommandKind::Rename => Self::Rename,
            CommandKind::Move => Self::Move,
            CommandKind::Delete => Self::Delete,
            CommandKind::SetEncryptionDefault => Self::SetEncryptionDefault,
            CommandKind::CancelOperation => Self::CancelOperation,
            CommandKind::LabelOperation => Self::LabelOperation,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OperationState {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationSummary {
    pub request_id: RequestId,
    pub kind: OperationKind,
    pub state: OperationState,
    pub progress: Progress,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationSummaryDetailed {
    pub request_id: RequestId,
    pub kind: OperationKind,
    pub state: OperationState,
    pub progress: Progress,
    pub label: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationList {
    pub operations: Vec<OperationSummary>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationListDetailed {
    pub operations: Vec<OperationSummaryDetailed>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalKind {
    VaultApply,
    Rebuild,
    Upload,
    Delete,
    Migration,
    PasswordChange,
    VaultKeyRotation,
    RecoverySetReplacement,
    MasterAccountMove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalState {
    Pending,
    Applied,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalEntrySummary {
    pub operation_id: RequestId,
    pub kind: JournalKind,
    pub state: JournalState,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub payload_state: Option<String>,
    pub payload_bytes: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalList {
    pub entries: Vec<JournalEntrySummary>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "trace" => Some(Self::Trace),
            "debug" => Some(Self::Debug),
            "info" => Some(Self::Info),
            "warn" => Some(Self::Warn),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogLine {
    pub timestamp: String,
    pub level: LogLevel,
    pub target: String,
    pub message: String,
    pub fields: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogList {
    pub lines: Vec<LogLine>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SyncState {
    Idle,
    Polling,
    Committing,
    PausedForRotation,
    Offline,
    Conflict,
}
