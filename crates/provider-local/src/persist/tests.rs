#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]
use provider_api::{
    validate_display_identifier, ObjectInfo, ProviderChecksumAlg, ProviderHash, ProviderObjectId,
    ProviderTimestamp, QuotaState,
};

use crate::state::{Account, FactoryState, StoredKind, StoredObject};

use std::sync::Arc;

use super::*;
use provider_api::{Clock, DisplayIdentifier};
use types::Timestamp;

struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> Result<Timestamp, support::Error> {
        Ok(Timestamp { unix_ms: 0 })
    }
}

struct FixedRng;

impl support::Rng for FixedRng {
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), support::Error> {
        for (index, byte) in dest.iter_mut().enumerate() {
            *byte = (index as u8).wrapping_add(9);
        }
        Ok(())
    }
}

#[test]
fn version_one_metadata_without_sessions_restores_accounts_and_objects() {
    static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let id = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let root = std::env::temp_dir().join(format!("unifs-meta-v1-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let store =
        crate::object_store::ObjectStore::open(&root, Box::new(FixedRng)).expect("object store");
    let state = state();
    let id = ProviderObjectId::parse_bytes(&state.accounts[0].objects[1].info.provider_object_id)
        .expect("file id");
    store.write(&id, b"abc").expect("blob");

    let bytes = encode_metadata_v1(&state).expect("version one encoding");
    let restored = decode_metadata(&bytes, &store).expect("legacy state survives");
    assert_eq!(restored.accounts.len(), 1);
    assert_eq!(restored.accounts[0].objects.len(), 2);
    assert!(restored.accounts[0].sessions.is_empty());
    assert_eq!(restored.accounts[0].objects[1].bytes, b"abc".to_vec());

    let _ = std::fs::remove_dir_all(root);
}

fn display(text: &str) -> DisplayIdentifier {
    validate_display_identifier(text).expect("valid display identifier")
}

fn account() -> Account {
    Account {
        number: 7,
        display_identifier: display("user-7@mock.local"),
        credentials: vec![1, 0, 0, 0, 0, 0, 0, 0, 7],
        alignment: 262_144,
        range_reads: true,
        quota: QuotaState::Finite { total_bytes: 100, used_bytes: 10 },
        pin_sum: 5,
        object_counter: 2,
        session_counter: 9,
        objects: vec![
            StoredObject {
                info: ObjectInfo {
                    provider_object_id: b"m1".to_vec(),
                    name: b"unifs".to_vec(),
                    size: 0,
                    created_at: ProviderTimestamp::from_provider_string(
                        "2026-01-02T03:04:05.000Z".to_owned(),
                    ),
                    modified_at: ProviderTimestamp::from_provider_string(
                        "2026-01-02T03:04:05.000Z".to_owned(),
                    ),
                    checksum: None,
                },
                parent: None,
                kind: StoredKind::Folder,
                bytes: Vec::new(),
            },
            StoredObject {
                info: ObjectInfo {
                    provider_object_id: b"m2".to_vec(),
                    name: b"hello.txt".to_vec(),
                    size: 3,
                    created_at: ProviderTimestamp::from_provider_string(
                        "2026-01-02T03:04:06.000Z".to_owned(),
                    ),
                    modified_at: ProviderTimestamp::from_provider_string(
                        "2026-01-02T03:04:06.000Z".to_owned(),
                    ),
                    checksum: Some(ProviderHash {
                        algorithm: ProviderChecksumAlg::Md5,
                        digest: vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
                    }),
                },
                parent: Some("m1".to_owned()),
                kind: StoredKind::File,
                bytes: b"abc".to_vec(),
            },
        ],
        sessions: Vec::new(),
        fail_after_upload: None,
        fail_after_download: None,
        issued_page_tokens: Vec::new(),
        revoked: false,
        armed: None,
        download_opens: Vec::new(),
    }
}

fn state() -> FactoryState {
    FactoryState {
        clock: Arc::new(FixedClock),
        alignment: 262_144,
        range_reads: true,
        initial_quota: QuotaState::Finite { total_bytes: 100, used_bytes: 0 },
        account_counter: 7,
        accounts: vec![account()],
        authorize_arm: None,
        authorize_delay_ms: 0,
        sleeper: None,
        persist: None,
        store: None,
        persist_failure: None,
        persist_reporter: Arc::new(crate::diagnostics::QuietReporter),
    }
}

#[test]
fn encode_then_decode_preserves_the_durable_state() {
    let state = state();
    let bytes = encode(&state).expect("encode");
    let restored = decode(&bytes).expect("decode");
    assert_eq!(restored.account_counter, 7);
    let restored = &restored.accounts[0];
    assert_eq!(restored.number, 7);
    assert_eq!(restored.display_identifier.as_str(), "user-7@mock.local");
    assert_eq!(restored.credentials, vec![1, 0, 0, 0, 0, 0, 0, 0, 7]);
    assert_eq!(restored.alignment, 262_144);
    assert!(restored.range_reads);
    assert_eq!(restored.quota, QuotaState::Finite { total_bytes: 100, used_bytes: 10 });
    assert_eq!(restored.pin_sum, 5);
    assert_eq!(restored.object_counter, 2);
    assert_eq!(restored.session_counter, 0);
    assert_eq!(restored.objects.len(), 2);
    assert_eq!(restored.objects[0].kind, StoredKind::Folder);
    assert_eq!(restored.objects[0].parent, None);
    assert_eq!(restored.objects[1].kind, StoredKind::File);
    assert_eq!(restored.objects[1].parent, Some("m1".to_owned()));
    assert_eq!(restored.objects[1].bytes, b"abc".to_vec());
    assert_eq!(restored.objects[1].info.created_at.original_string, "2026-01-02T03:04:06.000Z");
    assert!(restored.objects[1].info.checksum.is_some());
}

#[test]
fn every_truncation_of_a_valid_buffer_decodes_to_none() {
    let bytes = encode(&state()).expect("encode");
    for cut in 0..bytes.len() {
        assert!(decode(&bytes[..cut]).is_none(), "cut at {cut} must not decode");
    }
}

#[test]
fn a_wrong_magic_or_unknown_version_decodes_to_none() {
    let bytes = encode(&state()).expect("encode");
    let mut wrong_magic = bytes.clone();
    wrong_magic[0] = b'X';
    assert!(decode(&wrong_magic).is_none());

    let mut unknown_version = bytes;
    unknown_version[4] = 99;
    assert!(decode(&unknown_version).is_none());
}

#[test]
fn an_invalid_name_or_credentials_decodes_to_none() {
    let mut empty_name = state();
    empty_name.accounts[0].objects[1].info.name = Vec::new();
    let bytes = encode(&empty_name).expect("encode");
    assert!(decode(&bytes).is_none());

    let mut over_long_credentials = state();
    over_long_credentials.accounts[0].credentials = vec![1; 5000];
    let bytes = encode(&over_long_credentials).expect("encode");
    assert!(decode(&bytes).is_none());
}

#[test]
fn a_declared_count_is_bounded_by_the_remaining_input() {
    assert!(bounded_count(u32::MAX, 0).is_none());
    assert_eq!(bounded_count(2, 2), Some(2));
    assert!(bounded_count(3, 2).is_none());
}

#[test]
fn a_byte_count_that_does_not_fit_u32_is_rejected() {
    if let Ok(len) = usize::try_from(u64::from(u32::MAX) + 1) {
        assert!(len_as_u32(len).is_err());
    }
    assert!(len_as_u32(0).is_ok());
}

#[test]
fn an_account_counter_below_a_restored_number_decodes_to_none() {
    let mut invalid = state();
    invalid.account_counter = 1;
    let bytes = encode(&invalid).expect("encode");
    assert!(decode(&bytes).is_none());
}

#[test]
fn duplicate_restored_account_numbers_decode_to_none() {
    let mut duplicate = state();
    let mut second = account();
    second.display_identifier = display("user-7-copy@mock.local");
    duplicate.accounts.push(second);
    let bytes = encode(&duplicate).expect("encode");
    assert!(decode(&bytes).is_none());
}
