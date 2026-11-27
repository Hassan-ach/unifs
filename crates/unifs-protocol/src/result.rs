use serde::{Deserialize, Serialize};
use unifs_types::{
    AccountId, EncryptionMode, EnvelopeRevision, KeyVersion, NodeId, RequestId, VaultId,
};

use crate::dto::{AccountSummary, NodeSummary};
use crate::secret::RecoveryKeySet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UnlockMethod {
    Password,
    RecoveryKey,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "result", content = "payload")]
pub enum CommandResult {
    AccountConnected { account: AccountSummary },
    AccountDisconnected { account_id: AccountId },
    AccountRemoved { account_id: AccountId },
    VaultCreated { vault_id: VaultId, encryption_default: EncryptionMode },
    VaultUnlocked { vault_id: VaultId, envelope_revision: EnvelopeRevision, method: UnlockMethod },
    PasswordChanged { envelope_revision: EnvelopeRevision },
    RecoveryKeysRegenerated { keys: RecoveryKeySet },
    VaultKeyRotated { key_version: KeyVersion, envelope_revision: EnvelopeRevision },
    UploadCompleted { files: Vec<NodeSummary> },
    DownloadCompleted { file_id: NodeId, bytes_written: u64 },
    FolderCreated { folder: NodeSummary },
    Renamed { node_id: NodeId, name: String },
    Moved { node_id: NodeId, parent_id: NodeId },
    Deleted { node_id: NodeId },
    EncryptionDefaultSet { mode: EncryptionMode },
    OperationCancelled { target_request_id: RequestId },
}
