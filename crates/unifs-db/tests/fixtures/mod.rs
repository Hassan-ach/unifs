use std::fmt::Write as _;

use unifs_types::{AccountId, DeviceId, NodeId, RequestId, StorageConfig, Timestamp, VaultId};

pub const T0: Timestamp = Timestamp { unix_ms: 1_700_000_000_000 };
pub const T1: Timestamp = Timestamp { unix_ms: 1_700_000_001_000 };
pub const T2: Timestamp = Timestamp { unix_ms: 1_700_000_002_000 };

pub fn uuid_text(value: u128) -> String {
    let bytes = value.to_be_bytes();
    let mut out = String::with_capacity(36);
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        write!(out, "{byte:02x}").unwrap();
    }
    out
}

pub fn request(value: u128) -> RequestId {
    RequestId::parse_str(&uuid_text(value)).unwrap()
}

pub fn vault_id(value: u128) -> VaultId {
    VaultId::parse_str(&uuid_text(value)).unwrap()
}

pub fn device_id(value: u128) -> DeviceId {
    DeviceId::parse_str(&uuid_text(value)).unwrap()
}

pub fn account_id(value: u128) -> AccountId {
    AccountId::parse_str(&uuid_text(value)).unwrap()
}

#[allow(dead_code)]
pub fn node_id(value: u128) -> NodeId {
    NodeId::parse_str(&uuid_text(value)).unwrap()
}

pub fn plain_storage_config() -> StorageConfig {
    StorageConfig::new_vault_default(unifs_types::EncryptionMode::Plain)
}
