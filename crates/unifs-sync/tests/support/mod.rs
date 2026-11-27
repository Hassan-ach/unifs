#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use unifs_provider_api::ObjectInfo;
use unifs_types::{ProviderTimestamp, Timestamp, VaultRevision};

pub fn change_name(revision: u64, suffix: &str) -> String {
    format!("change-{revision:020}-{suffix}")
}

pub fn envelope_name(revision: u64) -> String {
    format!("envelope-{revision:020}")
}

pub fn object(name: &str, created_ms: i64, id: &str) -> ObjectInfo {
    ObjectInfo {
        provider_object_id: id.as_bytes().to_vec(),
        name: name.as_bytes().to_vec(),
        size: 1,
        created_at: ProviderTimestamp {
            original_string: created_ms.to_string(),
            parsed_unix_ms: Some(created_ms),
        },
        modified_at: ProviderTimestamp {
            original_string: created_ms.to_string(),
            parsed_unix_ms: Some(created_ms),
        },
        checksum: None,
    }
}

pub fn change_object(revision: u64, suffix: &str, created_ms: i64, id: &str) -> ObjectInfo {
    object(&change_name(revision, suffix), created_ms, id)
}

pub fn envelope_object(revision: u64, created_ms: i64, id: &str) -> ObjectInfo {
    object(&envelope_name(revision), created_ms, id)
}

pub fn revision(value: u64) -> VaultRevision {
    VaultRevision(value)
}

pub fn timestamp(unix_ms: i64) -> Timestamp {
    Timestamp { unix_ms }
}
