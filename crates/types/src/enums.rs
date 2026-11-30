use serde::{Deserialize, Serialize};

use crate::error::Error;

macro_rules! wire_enum {
    (
        $(#[$meta:meta])*
        $name:ident { $($variant:ident => $wire:literal),+ $(,)? }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $(
                #[serde(rename = $wire)]
                $variant,
            )+
        }

        impl TryFrom<String> for $name {
            type Error = Error;

            fn try_from(value: String) -> Result<Self, Self::Error> {
                match value.as_str() {
                    $($wire => Ok(Self::$variant),)+
                    _ => Err(Error::internal_invalid_enum()),
                }
            }
        }
    };
}

wire_enum! {

    ProviderId { Gdrive => "gdrive", Local => "local" }
}

wire_enum! {

    AccountRole { Master => "master", Secondary => "secondary", Backup => "backup" }
}

wire_enum! {

    AccountStatus { Active => "active", Disconnected => "disconnected" }
}

wire_enum! {

    NodeKind { File => "file", Folder => "folder" }
}

wire_enum! {

    NodeStatus {
        Complete => "complete",
        Flagged => "flagged",
        Deleting => "deleting",
        Pending => "pending",
    }
}

wire_enum! {

    PartStatus {
        Pending => "pending",
        Complete => "complete",
        Verified => "verified",
        Deleting => "deleting",
    }
}

wire_enum! {

    EncryptionMode { Encrypted => "encrypted", Plain => "plain" }
}

wire_enum! {

    ProviderChecksumAlg { Md5 => "md5" }
}

wire_enum! {

    PendingVaultOpKind {
        Migration => "migration",
        VaultKeyRotation => "vault_key_rotation",
        RecoverySetReplacement => "recovery_set_replacement",
        MasterAccountMove => "master_account_move",
    }
}

wire_enum! {

    RotationScope { VaultKey => "vault_key" }
}
