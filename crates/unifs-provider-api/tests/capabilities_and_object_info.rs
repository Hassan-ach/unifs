//! specs/unifs-provider-api.md §11 micro-feature 3: capabilities and object info.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use unifs_provider_api::{
    validate_capabilities, validate_display_identifier, validate_object_info, Capabilities, Error,
    ObjectInfo, ProviderChecksumAlg, ProviderHash, ProviderTimestamp,
};

fn info() -> ObjectInfo {
    ObjectInfo {
        provider_object_id: b"object-1".to_vec(),
        name: b"file.bin".to_vec(),
        size: 42,
        created_at: ProviderTimestamp::from_provider_string("2026-01-01T00:00:00Z".to_owned()),
        modified_at: ProviderTimestamp::from_provider_string("2026-01-02T00:00:00Z".to_owned()),
        checksum: None,
    }
}

#[test]
fn capabilities_require_positive_alignment_and_md5() {
    assert_eq!(
        validate_capabilities(0, ProviderChecksumAlg::Md5, true).unwrap_err(),
        Error::capabilities_alignment()
    );
    for alignment in [1, 262144] {
        let accepted = validate_capabilities(alignment, ProviderChecksumAlg::Md5, false).unwrap();
        assert_eq!(
            accepted,
            Capabilities {
                piece_alignment: alignment,
                checksum_algorithm: ProviderChecksumAlg::Md5,
                range_reads: false
            }
        );
    }
}

#[test]
fn object_info_checks_fields_in_declared_order() {
    assert_eq!(validate_object_info(&info()).unwrap(), info());

    let bad_id = ObjectInfo { provider_object_id: vec![b'a'; 257], ..info() };
    assert_eq!(validate_object_info(&bad_id).unwrap_err(), Error::object_id_invalid());
    let invalid_utf8 = ObjectInfo { provider_object_id: vec![0xFF], ..info() };
    assert_eq!(validate_object_info(&invalid_utf8).unwrap_err(), Error::object_id_invalid());
    assert_eq!(
        validate_object_info(&ObjectInfo { provider_object_id: vec![b'a'; 256], ..info() })
            .unwrap()
            .provider_object_id
            .len(),
        256
    );

    let bad_name = ObjectInfo { name: b"a/b".to_vec(), ..info() };
    assert_eq!(validate_object_info(&bad_name).unwrap_err(), Error::object_name_invalid());

    let bad_time = ObjectInfo {
        created_at: ProviderTimestamp { original_string: "x".repeat(65), parsed_unix_ms: None },
        ..info()
    };
    assert_eq!(validate_object_info(&bad_time).unwrap_err(), Error::object_info_timestamp());
    let bad_modified = ObjectInfo {
        modified_at: ProviderTimestamp { original_string: "x".repeat(65), parsed_unix_ms: None },
        ..info()
    };
    assert_eq!(validate_object_info(&bad_modified).unwrap_err(), Error::object_info_timestamp());

    for len in [15usize, 17] {
        let bad_checksum = ObjectInfo {
            checksum: Some(ProviderHash {
                algorithm: ProviderChecksumAlg::Md5,
                digest: vec![0; len],
            }),
            ..info()
        };
        assert_eq!(validate_object_info(&bad_checksum).unwrap_err(), Error::checksum_invalid());
    }
    let good_checksum = ObjectInfo {
        checksum: Some(ProviderHash { algorithm: ProviderChecksumAlg::Md5, digest: vec![0; 16] }),
        ..info()
    };
    assert_eq!(validate_object_info(&good_checksum).unwrap(), good_checksum);

    let both_bad = ObjectInfo { name: b"a/b".to_vec(), ..bad_id };
    assert_eq!(validate_object_info(&both_bad).unwrap_err(), Error::object_id_invalid());
}

#[test]
fn display_identifiers_accept_non_empty_text_up_to_320_characters() {
    assert_eq!(validate_display_identifier("").unwrap_err(), Error::display_identifier_invalid());
    let max = "é".repeat(320);
    assert_eq!(validate_display_identifier(&max).unwrap().as_str(), max);
    assert_eq!(
        validate_display_identifier(&"é".repeat(321)).unwrap_err(),
        Error::display_identifier_invalid()
    );
    let accepted = validate_display_identifier("user@example.com").unwrap();
    assert_eq!(format!("{accepted:?}"), "display_identifier:[redacted]");
}
