use unifs_protocol::{FlagReason, StorageStatsReport};
use unifs_types::{EncryptionMode, NodeId};

use crate::state::Failure;

#[derive(Default)]
pub struct Dashboard {
    pub stats: Option<StorageStatsReport>,
    pub encryption: Option<EncryptionMode>,
    pub copies: Option<(u8, u8)>,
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
mod tests {
    use super::*;

    #[test]
    fn byte_sizes_read_in_binary_units() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1_024), "1.0 KiB");
        assert_eq!(format_bytes(1_536), "1.5 KiB");
        assert_eq!(format_bytes(1_048_576), "1.0 MiB");
        assert_eq!(format_bytes(1_073_741_824), "1.0 GiB");
        assert_eq!(format_bytes(1_099_511_627_776), "1.0 TiB");
    }

    #[test]
    fn every_flag_reason_has_a_label() {
        for reason in [
            FlagReason::ProviderChecksumMismatch,
            FlagReason::ProviderSizeMismatch,
            FlagReason::ProviderModified,
            FlagReason::ProviderObjectMissing,
            FlagReason::AuthenticationFailed,
        ] {
            assert!(!flag_label(reason).is_empty());
        }
    }

    #[test]
    fn flagging_the_same_node_replaces_the_reason() {
        let mut dashboard = Dashboard::default();
        let id = NodeId::parse_str("22222222-2222-4222-8222-222222222222").expect("node");
        dashboard.flag(id, FlagReason::ProviderChecksumMismatch);
        dashboard.flag(id, FlagReason::ProviderModified);
        assert_eq!(dashboard.flagged.len(), 1);
        assert_eq!(
            dashboard.flagged.first().map(|entry| entry.1),
            Some(FlagReason::ProviderModified)
        );
    }
}
