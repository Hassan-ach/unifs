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
    assert_eq!(dashboard.flagged.first().map(|entry| entry.1), Some(FlagReason::ProviderModified));
}
