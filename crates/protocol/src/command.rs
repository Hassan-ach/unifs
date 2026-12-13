use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use types::{AccountId, EncryptionMode, NodeId, ProviderId, RequestId};

use crate::secret::SecretString;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "command", content = "payload")]
pub enum Command {
    ConnectAccount { provider: ProviderId, reconnect_account_id: Option<AccountId> },
    DisconnectAccount { account_id: AccountId },
    RemoveAccount { account_id: AccountId },
    CreateVault { password: SecretString, encryption_default: EncryptionMode },
    UnlockVault { password: SecretString },
    UnlockWithRecoveryKey { recovery_key: SecretString, new_password: SecretString },
    ChangePassword { current_password: SecretString, new_password: SecretString },
    RegenerateRecoveryKeys { password: SecretString },
    ConfirmRecoveryKeysSaved,
    AcknowledgeRecoveryKeys,
    RotateVaultKey { password: SecretString },
    UploadFiles { parent_id: NodeId, paths: Vec<PathBuf>, encryption: Option<EncryptionMode> },
    DownloadFile { file_id: NodeId, destination: PathBuf },
    CreateFolder { parent_id: NodeId, name: String },
    Rename { node_id: NodeId, new_name: String },
    Move { node_id: NodeId, new_parent_id: NodeId },
    Delete { node_id: NodeId },
    SetEncryptionDefault { mode: EncryptionMode },
    CancelOperation { target_request_id: RequestId },
    LabelOperation { request_id: RequestId, label: String },
}

impl Command {
    pub fn kind(&self) -> CommandKind {
        match self {
            Self::ConnectAccount { .. } => CommandKind::ConnectAccount,
            Self::DisconnectAccount { .. } => CommandKind::DisconnectAccount,
            Self::RemoveAccount { .. } => CommandKind::RemoveAccount,
            Self::CreateVault { .. } => CommandKind::CreateVault,
            Self::UnlockVault { .. } => CommandKind::UnlockVault,
            Self::UnlockWithRecoveryKey { .. } => CommandKind::UnlockWithRecoveryKey,
            Self::ChangePassword { .. } => CommandKind::ChangePassword,
            Self::RegenerateRecoveryKeys { .. } => CommandKind::RegenerateRecoveryKeys,
            Self::ConfirmRecoveryKeysSaved => CommandKind::ConfirmRecoveryKeysSaved,
            Self::AcknowledgeRecoveryKeys => CommandKind::AcknowledgeRecoveryKeys,
            Self::RotateVaultKey { .. } => CommandKind::RotateVaultKey,
            Self::UploadFiles { .. } => CommandKind::UploadFiles,
            Self::DownloadFile { .. } => CommandKind::DownloadFile,
            Self::CreateFolder { .. } => CommandKind::CreateFolder,
            Self::Rename { .. } => CommandKind::Rename,
            Self::Move { .. } => CommandKind::Move,
            Self::Delete { .. } => CommandKind::Delete,
            Self::SetEncryptionDefault { .. } => CommandKind::SetEncryptionDefault,
            Self::CancelOperation { .. } => CommandKind::CancelOperation,
            Self::LabelOperation { .. } => CommandKind::LabelOperation,
        }
    }

    pub fn contains_secret(&self) -> bool {
        self.kind().contains_secret()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CommandKind {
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

impl CommandKind {
    pub fn contains_secret(&self) -> bool {
        matches!(
            self,
            Self::CreateVault
                | Self::UnlockVault
                | Self::UnlockWithRecoveryKey
                | Self::ChangePassword
                | Self::RegenerateRecoveryKeys
                | Self::RotateVaultKey
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CommandEnvelope {
    request_id: RequestId,
    command: Command,
}

impl CommandEnvelope {
    pub fn new(request_id: RequestId, command: Command) -> Self {
        Self { request_id, command }
    }

    pub fn request_id(&self) -> RequestId {
        self.request_id
    }

    pub fn command(&self) -> &Command {
        &self.command
    }

    pub fn into_parts(self) -> (RequestId, Command) {
        (self.request_id, self.command)
    }

    pub fn idempotency_key(&self) -> IdempotencyKey {
        IdempotencyKey(self.request_id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct IdempotencyKey(RequestId);

impl IdempotencyKey {
    pub fn request_id(&self) -> RequestId {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReplayState {
    FirstSubmission,
    Replay,
}

pub fn classify_submission(original: &CommandEnvelope, candidate: &CommandEnvelope) -> ReplayState {
    if original.request_id() == candidate.request_id() {
        ReplayState::Replay
    } else {
        ReplayState::FirstSubmission
    }
}
