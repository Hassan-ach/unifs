#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod fixtures;

use proptest::prelude::*;

use support::test_util::{FailingRng, FixedSeedRng};
use support::{AppConfig, Rng};
use types::{EnvelopeRevision, KeyVersion, LookupId, VaultRevision};

use vault::{
    ChangeRecordName, EnvelopeObjectName, SnapshotObjectName, VaultObjectKind, VaultObjectName,
};

#[test]
fn every_fixture_name_round_trips() {
    for row in fixtures::name_rows().into_iter().filter(|row| row.category == "valid") {
        let parsed = VaultObjectName::parse(&row.text).unwrap();
        assert_eq!(parsed.to_string(), row.text);
        match row.kind.as_str() {
            "envelope" => {
                let revision = row.revision.parse::<u64>().unwrap();
                let name = EnvelopeObjectName::parse(&row.text).unwrap();
                assert_eq!(name.revision(), EnvelopeRevision(revision));
                assert_eq!(parsed.kind(), VaultObjectKind::Envelope);
            }
            "snapshot" => {
                let revision = row.revision.parse::<u64>().unwrap();
                let name = SnapshotObjectName::parse(&row.text).unwrap();
                assert_eq!(name.revision(), VaultRevision(revision));
                assert_eq!(parsed.kind(), VaultObjectKind::Snapshot);
            }
            "change" => {
                let revision = row.revision.parse::<u64>().unwrap();
                let name = ChangeRecordName::parse(&row.text).unwrap();
                assert_eq!(name.revision(), VaultRevision(revision));
                assert_eq!(name.suffix_hex(), row.suffix);
                assert_eq!(parsed.kind(), VaultObjectKind::ChangeRecord);
            }
            "recovery" => {
                assert!(matches!(parsed, VaultObjectName::RecoveryCopy(_)));
                assert_eq!(parsed.kind(), VaultObjectKind::RecoveryCopy);
                assert_eq!(LookupId::parse_hex(&row.text).unwrap().to_lower_hex(), row.text);
            }
            other => panic!("unknown valid fixture kind {other}"),
        }
    }
}

#[test]
fn fixture_invalid_names_report_the_documented_code() {
    for row in fixtures::name_rows().into_iter().filter(|row| row.category == "invalid") {
        let error = VaultObjectName::parse(&row.text).unwrap_err();
        let expected = format!("vault.name.{}", row.kind);
        assert_eq!(error.code(), expected, "input {}", row.text);
        assert_eq!(error.stable_kind(), types::ErrorKind::Integrity);
    }
}

#[test]
fn revisions_render_with_twenty_digits() {
    let zero = SnapshotObjectName::new(VaultRevision(0)).to_string();
    assert_eq!(zero, "snapshot-00000000000000000000");
    let max = SnapshotObjectName::new(VaultRevision(u64::MAX)).to_string();
    assert_eq!(max, "snapshot-18446744073709551615");
    let envelope = EnvelopeObjectName::new(EnvelopeRevision(7)).to_string();
    assert_eq!(envelope, "envelope-00000000000000000007");
}

#[test]
fn generated_change_suffix_comes_from_the_injected_rng() {
    let mut expected_rng = FixedSeedRng::new(11);
    let mut expected = [0u8; 4];
    expected_rng.fill_bytes(&mut expected).unwrap();
    let expected_hex: String = expected.iter().map(|byte| format!("{byte:02x}")).collect();

    let mut rng = FixedSeedRng::new(11);
    let name = ChangeRecordName::new(VaultRevision(9), &mut rng).unwrap();
    assert_eq!(name.suffix_bytes(), expected);
    assert_eq!(name.suffix_hex(), expected_hex);
    assert_eq!(name.to_string(), format!("change-00000000000000000009-{expected_hex}"));
}

#[test]
fn change_name_generation_reports_rng_failure() {
    let error = ChangeRecordName::new(VaultRevision(1), &mut FailingRng).unwrap_err();
    assert_eq!(error.code(), "vault.rng.entropy_unavailable");
    assert_eq!(error.stable_kind(), types::ErrorKind::Bug);
}

#[test]
fn name_ordering_uses_revision_then_suffix() {
    let first = SnapshotObjectName::new(VaultRevision(1));
    let second = SnapshotObjectName::new(VaultRevision(2));
    assert!(first < second);

    let low = ChangeRecordName::from_suffix(VaultRevision(5), [0, 0, 0, 1]);
    let high = ChangeRecordName::from_suffix(VaultRevision(5), [0, 0, 0, 2]);
    assert!(low < high);
    let later = ChangeRecordName::from_suffix(VaultRevision(6), [0, 0, 0, 0]);
    assert!(high < later);

    let envelope = VaultObjectName::Envelope(EnvelopeObjectName::new(EnvelopeRevision(1)));
    let snapshot = VaultObjectName::Snapshot(SnapshotObjectName::new(VaultRevision(1)));
    assert!(envelope < snapshot);
}

#[test]
fn recovery_copy_display_is_lowercase_hex() {
    let text = "00112233445566778899aabbccddeeff";
    let name = VaultObjectName::RecoveryCopy(LookupId::parse_hex(text).unwrap());
    assert_eq!(name.to_string(), text);
    assert_eq!(VaultObjectName::parse(text).unwrap(), name);
}

#[test]
fn an_envelope_header_revision_must_match_its_object_name() {
    let limits = crypto::Argon2Limits::from_config(&AppConfig::defaults());
    let policy = crypto::Argon2Policy::new(19456, 2, 1);
    let keys = crypto::EnvelopeKeys::new(
        vec![crypto::VersionedKey::new(KeyVersion(1), crypto::SecretKey::from_bytes([0x11; 32]))],
        vec![crypto::VersionedKey::new(KeyVersion(1), crypto::SecretKey::from_bytes([0x22; 32]))],
    )
    .unwrap();
    let sealed = crypto::seal_envelope(
        b"password",
        EnvelopeRevision(4),
        &keys,
        &policy,
        &limits,
        &mut FixedSeedRng::new(21),
    )
    .unwrap();

    let matching = EnvelopeObjectName::new(EnvelopeRevision(4));
    assert!(matching.open(b"password", &sealed, &limits).is_ok());

    let mismatched = EnvelopeObjectName::new(EnvelopeRevision(5));
    assert_eq!(
        mismatched.open(b"password", &sealed, &limits).unwrap_err(),
        crypto::Error::EnvelopeShape
    );
    assert_eq!(mismatched.open(b"wrong", &sealed, &limits).unwrap_err(), crypto::Error::Aead);
}

proptest! {
    #[test]
    fn any_revision_round_trips(revision in any::<u64>()) {
        let name = SnapshotObjectName::new(VaultRevision(revision));
        let text = name.to_string();
        let parsed = SnapshotObjectName::parse(&text).unwrap();
        prop_assert_eq!(parsed, name);
    }

    #[test]
    fn any_suffix_round_trips(revision in any::<u64>(), suffix in any::<[u8; 4]>()) {
        let name = ChangeRecordName::from_suffix(VaultRevision(revision), suffix);
        let text = name.to_string();
        let parsed = ChangeRecordName::parse(&text).unwrap();
        prop_assert_eq!(parsed, name);
    }

    #[test]
    fn arbitrary_text_never_panics(text in ".{0,80}") {
        let _ = VaultObjectName::parse(&text);
    }
}
