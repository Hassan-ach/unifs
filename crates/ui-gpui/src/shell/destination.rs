use gpui_kit::assets::IconName;
use types::{EncryptionMode, RequestId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Destination {
    Drive,
    Activity,
    Accounts,
    Security,
    Settings,
}

impl Destination {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Drive => "Drive",
            Self::Activity => "Activity",
            Self::Accounts => "Accounts",
            Self::Security => "Security",
            Self::Settings => "Settings",
        }
    }

    pub(crate) fn icon(self) -> IconName {
        match self {
            Self::Drive => IconName::FolderClosed,
            Self::Activity => IconName::LayoutDashboard,
            Self::Accounts => IconName::Users,
            Self::Security => IconName::ShieldCheck,
            Self::Settings => IconName::Settings,
        }
    }
}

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
