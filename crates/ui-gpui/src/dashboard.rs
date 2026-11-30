use protocol::{FlagReason, StorageStatsReport};
use types::{EncryptionMode, NodeId};

use crate::state::Failure;

#[derive(Default)]
pub struct Dashboard {
    pub stats: Option<StorageStatsReport>,
    pub encryption: Option<EncryptionMode>,
    pub copies: Option<(u8, u8)>,
    pub acknowledged: Option<bool>,
    pub failure: Option<Failure>,
    pub flagged: Vec<(NodeId, FlagReason)>,
}

impl Dashboard {
    pub fn flag(&mut self, node_id: NodeId, reason: FlagReason) {
        if let Some(entry) = self.flagged.iter_mut().find(|(id, _)| *id == node_id) {
            entry.1 = reason;
        } else {
            self.flagged.push((node_id, reason));
        }
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KIB: u64 = 1_024;
    const MIB: u64 = KIB * 1_024;
    const GIB: u64 = MIB * 1_024;
    const TIB: u64 = GIB * 1_024;
    if bytes >= TIB {
        return format!("{:.1} TiB", bytes as f64 / TIB as f64);
    }
    if bytes >= GIB {
        return format!("{:.1} GiB", bytes as f64 / GIB as f64);
    }
    if bytes >= MIB {
        return format!("{:.1} MiB", bytes as f64 / MIB as f64);
    }
    if bytes >= KIB {
        return format!("{:.1} KiB", bytes as f64 / KIB as f64);
    }
    format!("{bytes} B")
}

pub fn flag_label(reason: FlagReason) -> &'static str {
    match reason {
        FlagReason::ProviderChecksumMismatch => "Checksum mismatch",
        FlagReason::ProviderSizeMismatch => "Size mismatch",
        FlagReason::ProviderModified => "Changed outside Unifs",
        FlagReason::ProviderObjectMissing => "Missing from the provider",
        FlagReason::AuthenticationFailed => "Authentication failed",
    }
}

#[cfg(test)]
mod tests;
