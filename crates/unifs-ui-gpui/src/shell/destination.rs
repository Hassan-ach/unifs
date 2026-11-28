use gpui_kit::assets::IconName;
use unifs_types::{EncryptionMode, RequestId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Destination {
    Dashboard,
    Files,
    Accounts,
    Security,
    Settings,
}

impl Destination {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Dashboard => "Dashboard",
            Self::Files => "Files",
            Self::Accounts => "Accounts",
            Self::Security => "Security",
            Self::Settings => "Settings",
        }
    }

    pub(crate) fn icon(self) -> IconName {
        match self {
            Self::Dashboard => IconName::LayoutDashboard,
            Self::Files => IconName::FolderClosed,
            Self::Accounts => IconName::Users,
            Self::Security => IconName::ShieldCheck,
            Self::Settings => IconName::Settings,
        }
    }

    pub(crate) fn element_id(self) -> &'static str {
        match self {
            Self::Dashboard => "destination-dashboard",
            Self::Files => "destination-files",
            Self::Accounts => "destination-accounts",
            Self::Security => "destination-security",
            Self::Settings => "destination-settings",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Intent {
    ConnectAccount,
    CreateVault,
    ConfirmRecoveryKeys,
    Unlock,
    UnlockWithRecoveryKey,
    ConnectMoreAccount,
    DisconnectAccount(unifs_types::AccountId),
    RemoveAccount(unifs_types::AccountId),
    SetEncryption(EncryptionMode),
    CreateFolder,
    Rename,
    Move,
    Delete,
    Upload,
    Download(unifs_types::NodeId),
    CancelOperation(RequestId),
}
