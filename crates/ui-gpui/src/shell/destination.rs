use types::{EncryptionMode, RequestId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Intent {
    ConnectAccount,
    CreateVault,
    ConfirmRecoveryKeys,
    AcknowledgeRecoveryKeys,
    Unlock,
    UnlockWithRecoveryKey,
    ConnectMoreAccount,
    DisconnectAccount(types::AccountId),
    RemoveAccount(types::AccountId),
    SetEncryption(EncryptionMode),
    CreateFolder,
    Rename,
    Move,
    Delete(types::NodeId),
    Upload,
    Download(types::NodeId),
    CancelOperation(RequestId),
    ChangePassword,
    RegenerateRecoveryKeys,
    RotateVaultKey,
}
