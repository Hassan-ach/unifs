#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use proptest::prelude::*;
use unifs_crypto::{
    container_stored_size, decrypt_container, encrypt_container, hash_stored_bytes,
    open_envelope_header, read_plaintext_range, recovery_checksum, segment_count,
    segments_covering, ContainerContentType, ContainerHeader, EnvelopeKeys, RecoveryKey, SecretKey,
    VersionedKey, CONTAINER_HEADER_LEN,
};
use unifs_support::test_util::FixedSeedRng;
use unifs_types::{BindingId, KeyVersion};

fn header(segment_size: u32) -> ContainerHeader {
    ContainerHeader::new(
        ContainerContentType::File,
        KeyVersion(1),
        segment_size,
        BindingId::from_bytes([0x19; 16]),
        0,
        &mut FixedSeedRng::new(1),
    )
    .unwrap()
}

fn key() -> SecretKey {
    SecretKey::from_bytes([0x5A; 32])
}

proptest! {
    #[test]
    fn container_round_trips_for_any_plaintext_length(
        data in proptest::collection::vec(any::<u8>(), 0..400),
        segment_size in 1u32..64,
    ) {
        let header = header(segment_size);
        let sealed = encrypt_container(&key(), &header, &data).unwrap();
        prop_assert_eq!(
            sealed.len() as u64,
            container_stored_size(data.len() as u64, segment_size).unwrap()
        );
        prop_assert_eq!(decrypt_container(&key(), &sealed).unwrap(), data);
    }

    #[test]
    fn any_ciphertext_bit_flip_is_detected(
        data in proptest::collection::vec(any::<u8>(), 1..200),
        segment_size in 1u32..48,
        position_fraction in 0.0f64..1.0f64,
    ) {
        let header = header(segment_size);
        let sealed = encrypt_container(&key(), &header, &data).unwrap();
        let span = sealed.len() - CONTAINER_HEADER_LEN;
        let offset = CONTAINER_HEADER_LEN + ((position_fraction * span as f64) as usize).min(span - 1);
        let mut crafted = sealed;
        crafted[offset] ^= 1 << (offset % 8);
        prop_assert!(decrypt_container(&key(), &crafted).is_err());
    }

    #[test]
    fn stored_size_and_segment_count_always_agree(
        plaintext_len in 0u64..100_000,
        segment_size in 1u32..4096,
    ) {
        let count = segment_count(plaintext_len, segment_size).unwrap();
        prop_assert!(count >= 1);
        let expected = 57 + plaintext_len + 16 * count;
        prop_assert_eq!(container_stored_size(plaintext_len, segment_size).unwrap(), expected);
        let covered: u64 = (0..count)
            .map(|index| unifs_crypto::segment_plaintext_len(plaintext_len, index, segment_size).unwrap())
            .sum();
        prop_assert_eq!(covered, plaintext_len);
    }

    #[test]
    fn covering_segments_span_exactly_the_requested_range(
        plaintext_len in 1u64..10_000,
        segment_size in 1u32..256,
        start in 0u64..10_000,
        length in 1u64..500,
    ) {
        let start = start % plaintext_len;
        let length = length.min(plaintext_len - start);
        let covering = segments_covering(start, length, plaintext_len, segment_size).unwrap().unwrap();
        let first_start = covering.0 * u64::from(segment_size);
        let last_len = unifs_crypto::segment_plaintext_len(plaintext_len, covering.1, segment_size).unwrap();
        let last_end = covering.1 * u64::from(segment_size) + last_len;
        prop_assert!(first_start <= start);
        prop_assert!(last_end >= start + length);
    }

    #[test]
    fn a_partial_read_equals_the_matching_plaintext_slice(
        data in proptest::collection::vec(any::<u8>(), 0..300),
        segment_size in 1u32..40,
        start in 0u64..300,
        length in 0u64..80,
    ) {
        let header = header(segment_size);
        let sealed = encrypt_container(&key(), &header, &data).unwrap();
        let start = start % (data.len() as u64 + 1);
        let length = length.min(data.len() as u64 - start);
        let read = read_plaintext_range(
            &key(),
            &header,
            data.len() as u64,
            &sealed,
            start,
            length,
        )
        .unwrap();
        prop_assert_eq!(read, &data[start as usize..(start + length) as usize]);
    }

    #[test]
    fn recovery_keys_round_trip_for_any_secret(secret in any::<[u8; 32]>()) {
        let key = RecoveryKey::from_secret_bytes(secret);
        let text = key.encode();
        prop_assert_eq!(text.len(), 69);
        let parsed = RecoveryKey::parse(&text).unwrap();
        prop_assert!(parsed.ct_eq(&key));
    }

    #[test]
    fn a_decoded_payload_always_matches_its_checksum(payload in any::<[u8; 35]>()) {
        if let Ok(key) = RecoveryKey::from_payload(payload) {
            let prefix: &[u8; 33] = key.expose_payload()[..33].try_into().unwrap();
            prop_assert_eq!(&recovery_checksum(prefix)[..], &payload[33..]);
        }
    }

    #[test]
    fn arbitrary_bytes_never_panic_the_decoders(
        bytes in proptest::collection::vec(any::<u8>(), 0..256),
    ) {
        let _ = open_envelope_header(&bytes);
        let _ = ContainerHeader::decode(&bytes);
        let _ = decrypt_container(&key(), &bytes);
        let _ = RecoveryKey::parse(&String::from_utf8_lossy(&bytes));
        let _ = unifs_crypto::open_recovery_copy(
            &bytes,
            &RecoveryKey::from_secret_bytes([1u8; 32]),
        );
    }

    #[test]
    fn key_list_round_trips_for_any_valid_versions(
        vault_versions in proptest::collection::vec(1u32..1000, 1..3),
        file_version in 1u32..1000,
        vault_key in any::<[u8; 32]>(),
        file_key in any::<[u8; 32]>(),
    ) {
        let mut versions: Vec<u32> = Vec::new();
        for version in vault_versions {
            if !versions.contains(&version) {
                versions.push(version);
            }
        }
        versions.truncate(2);
        let vault = versions
            .iter()
            .map(|version| {
                VersionedKey::new(KeyVersion(*version), SecretKey::from_bytes(vault_key))
            })
            .collect();
        let file = vec![VersionedKey::new(KeyVersion(file_version), SecretKey::from_bytes(file_key))];
        let keys = EnvelopeKeys::new(vault, file).unwrap();
        let blob = unifs_crypto::encode_keys_blob(&keys).unwrap();
        let decoded = unifs_crypto::decode_keys_blob(blob.expose()).unwrap();
        prop_assert_eq!(decoded.vault_keys().len(), keys.vault_keys().len());
        prop_assert_eq!(
            decoded.file_keys()[0].version(),
            KeyVersion(file_version)
        );
    }

    #[test]
    fn hashing_is_incremental_and_order_sensitive(
        left in proptest::collection::vec(any::<u8>(), 0..100),
        right in proptest::collection::vec(any::<u8>(), 0..100),
    ) {
        let mut hasher = unifs_crypto::StoredBytesHasher::new();
        hasher.update(&left);
        hasher.update(&right);
        let mut joined = left.clone();
        joined.extend_from_slice(&right);
        prop_assert_eq!(hasher.finalize().digest, hash_stored_bytes(&joined).digest);
        if left != right {
            prop_assert_ne!(hash_stored_bytes(&left).digest, hash_stored_bytes(&right).digest);
        }
    }
}
