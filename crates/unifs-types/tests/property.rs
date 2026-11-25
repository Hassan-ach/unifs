//! Property tests (specs/unifs-types.md §11 item 18).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use proptest::prelude::*;
use uuid::Uuid;

use unifs_types::{CloudObjectName, LookupId, VaultId};

proptest! {
    #[test]
    fn uuid_parse_round_trip_random(v in any::<u128>()) {
        let uuid = Uuid::from_u128(v);
        let text = uuid.to_string();
        let id = VaultId::parse_str(&text).unwrap();
        prop_assert_eq!(id.as_uuid(), uuid);
    }

    #[test]
    fn lookup_hex_round_trip(bytes in proptest::array::uniform16(any::<u8>())) {
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let id = LookupId::parse_hex(&hex).unwrap();
        prop_assert_eq!(id.as_bytes(), &bytes);
    }

    #[test]
    fn cloud_name_rejects_bad_lengths(len in 0usize..64) {
        prop_assume!(len != 32);
        let s = "a".repeat(len);
        prop_assert!(CloudObjectName::parse_hex(&s).is_err());
    }
}
