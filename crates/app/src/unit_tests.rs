use protocol::FlagReason as ProtocolFlagReason;
use storage::FlagReason as StorageFlagReason;

use crate::progress::flag_reason;

#[test]
fn storage_flag_reasons_map_to_the_protocol_catalog() {
    let cases = [
        (StorageFlagReason::MetadataMismatch, ProtocolFlagReason::ProviderModified),
        (StorageFlagReason::ProviderSizeMismatch, ProtocolFlagReason::ProviderSizeMismatch),
        (StorageFlagReason::ChecksumMismatch, ProtocolFlagReason::ProviderChecksumMismatch),
        (StorageFlagReason::AppHashMismatch, ProtocolFlagReason::AppChecksumMismatch),
        (StorageFlagReason::ObjectMissing, ProtocolFlagReason::ProviderObjectMissing),
        (StorageFlagReason::DownloadShort, ProtocolFlagReason::ProviderSizeMismatch),
        (StorageFlagReason::DecodeFailed, ProtocolFlagReason::AuthenticationFailed),
    ];
    for (storage, protocol) in cases {
        assert_eq!(flag_reason(storage), protocol);
    }
}
