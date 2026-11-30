use types::{
    AccountRole, AccountStatus, EncryptionMode, NodeId, NodeKind, NodeStatus, PartStatus,
    ProviderId,
};

use crate::database::uuid_text;
use crate::error::Error;

pub(super) fn account_role_wire(value: AccountRole) -> &'static str {
    match value {
        AccountRole::Master => "master",
        AccountRole::Secondary => "secondary",
        AccountRole::Backup => "backup",
    }
}

pub(super) fn account_role_from(value: &str) -> Result<AccountRole, Error> {
    match value {
        "master" => Ok(AccountRole::Master),
        "secondary" => Ok(AccountRole::Secondary),
        "backup" => Ok(AccountRole::Backup),
        _ => Err(Error::meta_invalid()),
    }
}

pub(super) fn account_status_wire(value: AccountStatus) -> &'static str {
    match value {
        AccountStatus::Active => "active",
        AccountStatus::Disconnected => "disconnected",
    }
}

pub(super) fn account_status_from(value: &str) -> Result<AccountStatus, Error> {
    match value {
        "active" => Ok(AccountStatus::Active),
        "disconnected" => Ok(AccountStatus::Disconnected),
        _ => Err(Error::meta_invalid()),
    }
}

pub(super) fn node_kind_wire(value: NodeKind) -> &'static str {
    match value {
        NodeKind::File => "file",
        NodeKind::Folder => "folder",
    }
}

pub(super) fn node_kind_from(value: &str) -> Result<NodeKind, Error> {
    match value {
        "file" => Ok(NodeKind::File),
        "folder" => Ok(NodeKind::Folder),
        _ => Err(Error::decode()),
    }
}

pub(super) fn node_status_wire(value: NodeStatus) -> &'static str {
    match value {
        NodeStatus::Complete => "complete",
        NodeStatus::Flagged => "flagged",
        NodeStatus::Deleting => "deleting",
        NodeStatus::Pending => "pending",
    }
}

pub(super) fn node_status_from(value: &str) -> Result<NodeStatus, Error> {
    match value {
        "complete" => Ok(NodeStatus::Complete),
        "flagged" => Ok(NodeStatus::Flagged),
        "deleting" => Ok(NodeStatus::Deleting),
        "pending" => Ok(NodeStatus::Pending),
        _ => Err(Error::decode()),
    }
}

pub(super) fn encryption_mode_wire(value: EncryptionMode) -> &'static str {
    match value {
        EncryptionMode::Encrypted => "encrypted",
        EncryptionMode::Plain => "plain",
    }
}

pub(super) fn encryption_mode_from(value: &str) -> Result<EncryptionMode, Error> {
    match value {
        "encrypted" => Ok(EncryptionMode::Encrypted),
        "plain" => Ok(EncryptionMode::Plain),
        _ => Err(Error::decode()),
    }
}

pub(super) fn part_status_wire(value: PartStatus) -> &'static str {
    match value {
        PartStatus::Pending => "pending",
        PartStatus::Complete => "complete",
        PartStatus::Verified => "verified",
        PartStatus::Deleting => "deleting",
    }
}

pub(super) fn part_status_from(value: &str) -> Result<PartStatus, Error> {
    match value {
        "pending" => Ok(PartStatus::Pending),
        "complete" => Ok(PartStatus::Complete),
        "verified" => Ok(PartStatus::Verified),
        "deleting" => Ok(PartStatus::Deleting),
        _ => Err(Error::decode()),
    }
}

pub(super) fn provider_wire(value: ProviderId) -> &'static str {
    match value {
        ProviderId::Gdrive => "gdrive",
        ProviderId::Local => "local",
    }
}

pub(super) fn provider_from(value: &str) -> Result<ProviderId, Error> {
    match value {
        "gdrive" => Ok(ProviderId::Gdrive),
        "local" => Ok(ProviderId::Local),
        _ => Err(Error::meta_invalid()),
    }
}

pub(super) fn node_id_from_bytes(bytes: &[u8]) -> Result<NodeId, Error> {
    NodeId::parse_str(&uuid_text(bytes)?).map_err(|_| Error::decode())
}

pub(super) fn optional_node_id(bytes: Option<Vec<u8>>) -> Result<Option<NodeId>, Error> {
    bytes.as_deref().map(node_id_from_bytes).transpose()
}
