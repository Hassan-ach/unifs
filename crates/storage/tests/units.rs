#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{block_on, TestRng};
use storage::ProgressEvent;
use storage::{
    octet_stream_mime, random_object_name, AppHash, ContainerTransform, CryptoTransform,
    EncodeRequest, Error, FlagReason, FlagSink, NoFlags, NoProgress, NoRetryControl, ObjectProfile,
    OperationId, ProgressPhase, ProgressSink, RetryControl,
};
use types::{EncryptionMode as Mode, FileId, KeyVersion, Timestamp};

fn file() -> FileId {
    FileId::parse_str("10000000-0000-0000-0000-000000000001").expect("file")
}

fn plain(size: u64) -> ObjectProfile {
    ObjectProfile {
        file_id: file(),
        key_version: KeyVersion(1),
        encryption_mode: Mode::Plain,
        segment_size: 4,
        plaintext_size: size,
    }
}

fn encrypted(size: u64) -> ObjectProfile {
    ObjectProfile {
        file_id: file(),
        key_version: KeyVersion(1),
        encryption_mode: Mode::Encrypted,
        segment_size: 4,
        plaintext_size: size,
    }
}

#[test]
fn operation_ids_render_as_hex_and_debug() {
    let id = OperationId::from_bytes([0xab; 16]);
    assert_eq!(id.to_hex(), "abababababababababababababababab");
    assert!(format!("{id:?}").contains("abababab"));
    let mut rng = TestRng::new(1);
    let random = OperationId::random(&mut rng).expect("random");
    assert_ne!(random.as_bytes(), &[0u8; 16]);
}

#[test]
fn random_object_names_are_stable_hex_names() {
    let mut rng = TestRng::new(7);
    let first = random_object_name(&mut rng).expect("name");
    let second = random_object_name(&mut rng).expect("name");
    assert_ne!(first.cloud, second.cloud);
    assert_eq!(first.provider.as_bytes(), first.cloud.to_lower_hex().as_bytes());
    assert_eq!(first.provider.as_bytes().len(), 32);
    let mime = octet_stream_mime().expect("mime");
    assert_eq!(mime.as_bytes(), b"application/octet-stream");
}

#[test]
fn no_op_ports_do_nothing() {
    let progress = NoProgress;
    progress.emit(&ProgressEvent {
        operation_id: OperationId::from_bytes([1u8; 16]),
        phase: ProgressPhase::Done,
        completed_bytes: 0,
        total_bytes: 0,
    });
    let flags = NoFlags;
    flags.flag(&file(), FlagReason::MetadataMismatch);
    let retry = NoRetryControl;
    block_on(retry.before_retry(0)).expect("no retry wait");
}

#[test]
fn upload_flag_reasons_keep_checksum_and_metadata_apart() {
    assert_eq!(
        storage::flag_reason_for_error(&Error::ChecksumMismatch),
        FlagReason::ChecksumMismatch
    );
    assert_eq!(
        storage::flag_reason_for_error(&Error::MetadataMismatch),
        FlagReason::MetadataMismatch
    );
}

#[test]
fn plain_transform_round_trips_and_rejects_a_wrong_length() {
    let transform = ContainerTransform;
    assert_eq!(transform.stored_size(&plain(5)).expect("size"), 5);
    let mut rng = TestRng::new(2);
    let stored = transform
        .encode(EncodeRequest { profile: &plain(5), key: None, plaintext: b"hello" }, &mut rng)
        .expect("encode");
    assert_eq!(stored, b"hello");
    assert_eq!(transform.decode(&plain(5), None, &stored).expect("decode"), b"hello");
    assert!(matches!(
        transform.decode(&plain(4), None, &stored),
        Err(Error::StoredSizeMismatch { .. })
    ));
    assert_eq!(
        transform
            .decode_range(
                &plain(5),
                None,
                storage::StoredRange {
                    header_prefix: &[],
                    stored_start: 1,
                    stored: &stored[1..3],
                    start: 1,
                    length: 2,
                },
            )
            .expect("range"),
        b"el"
    );
    assert!(transform
        .decode_range(
            &plain(5),
            None,
            storage::StoredRange {
                header_prefix: &[],
                stored_start: 4,
                stored: &stored[4..],
                start: 4,
                length: 2,
            },
        )
        .is_err());
    assert_eq!(transform.stored_range(&plain(5), &[], 1, 2).expect("range"), (1, 2));
}

#[test]
fn encrypted_transform_round_trips_and_requires_a_key() {
    let transform = ContainerTransform;
    let profile = encrypted(5);
    let size = transform.stored_size(&profile).expect("size");
    assert!(size > 5);
    let key = crypto::SecretKey::from_bytes([4u8; 32]);
    let mut rng = TestRng::new(3);
    let stored = transform
        .encode(EncodeRequest { profile: &profile, key: Some(&key), plaintext: b"hello" }, &mut rng)
        .expect("encode");
    assert_eq!(u64::try_from(stored.len()).expect("len"), size);
    assert_eq!(transform.decode(&profile, Some(&key), &stored).expect("decode"), b"hello");
    let (offset, length) = transform.stored_range(&profile, &stored[..57], 1, 3).expect("range");
    let offset = usize::try_from(offset).expect("offset");
    let length = usize::try_from(length).expect("length");
    assert_eq!(
        transform
            .decode_range(
                &profile,
                Some(&key),
                storage::StoredRange {
                    header_prefix: &stored[..57],
                    stored_start: u64::try_from(offset).expect("offset"),
                    stored: &stored[offset..offset + length],
                    start: 1,
                    length: 3,
                },
            )
            .expect("range"),
        b"ell"
    );
    assert!(matches!(transform.decode(&profile, None, &stored), Err(Error::MissingKey)));
    let other = crypto::SecretKey::from_bytes([5u8; 32]);
    assert!(transform.decode(&profile, Some(&other), &stored).is_err());
    let (offset, length) = transform.stored_range(&profile, &stored[..57], 1, 3).expect("range");
    assert!(offset >= 57);
    assert!(length > 0);
    assert!(transform.stored_range(&profile, &stored[..57], 4, 2).is_err());
}

#[test]
fn a_transform_cannot_claim_a_stored_size_that_differs_from_the_plaintext() {
    let transform = ContainerTransform;
    let mut rng = TestRng::new(4);
    assert!(matches!(
        transform.encode(
            EncodeRequest { profile: &plain(6), key: None, plaintext: b"hello" },
            &mut rng,
        ),
        Err(Error::InvalidLayout)
    ));
}

#[test]
fn timestamps_and_encryption_constants_are_usable() {
    assert_eq!(Timestamp { unix_ms: 0 }.unix_ms, 0);
    assert!(matches!(Mode::Plain, Mode::Plain));
    assert_eq!(AppHash { digest: vec![0u8; 32] }.digest.len(), 32);
}
