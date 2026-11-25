//! Domain enumerations (specs/unifs-types.md §5.2).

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
    /// Cloud provider identifier. v1 allows `gdrive` only.
    ProviderId { Gdrive => "gdrive" }
}

wire_enum! {
    /// Role of an account inside the vault.
    AccountRole { Master => "master", Secondary => "secondary", Backup => "backup" }
}

wire_enum! {
    /// Whether the account can currently be used.
    AccountStatus { Active => "active", Disconnected => "disconnected" }
}

wire_enum! {
    /// File or folder.
    NodeKind { File => "file", Folder => "folder" }
}

wire_enum! {
    /// Lifecycle of a node.
    NodeStatus {
        Complete => "complete",
        Flagged => "flagged",
        Deleting => "deleting",
        Pending => "pending",
    }
}

wire_enum! {
    /// Lifecycle of one file part.
    PartStatus {
        Pending => "pending",
        Complete => "complete",
        Verified => "verified",
        Deleting => "deleting",
    }
}

wire_enum! {
    /// How file bytes are stored.
    EncryptionMode { Encrypted => "encrypted", Plain => "plain" }
}

wire_enum! {
    /// Provider checksum algorithm.
    ProviderChecksumAlg { Md5 => "md5" }
}

wire_enum! {
    /// Kind of operation recorded as pending in a snapshot.
    PendingVaultOpKind {
        Migration => "migration",
        VaultKeyRotation => "vault_key_rotation",
        RecoverySetReplacement => "recovery_set_replacement",
        MasterAccountMove => "master_account_move",
    }
}

wire_enum! {
    /// Scope of a key rotation. v1 is vault key only.
    RotationScope { VaultKey => "vault_key" }
}
