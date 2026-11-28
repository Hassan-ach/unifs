#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod fixtures;

use unifs_crypto::{
    container_stored_size, decrypt_container, encrypt_container, segment_count,
    ContainerContentType, ContainerHeader, Error, SecretKey, CONTAINER_HEADER_LEN,
};
use unifs_support::test_util::FixedSeedRng;
use unifs_types::{BindingId, KeyVersion};

fn header(segment_size: u32, seed: u64) -> ContainerHeader {
    ContainerHeader::new(
        ContainerContentType::Snapshot,
        KeyVersion(1),
        segment_size,
        BindingId::from_bytes([0xCD; 16]),
        5,
        &mut FixedSeedRng::new(seed),
    )
    .unwrap()
}

fn key() -> SecretKey {
    SecretKey::from_bytes([0x77; 32])
}

#[test]
fn empty_and_small_plaintexts_round_trip_with_one_segment() {
    for plaintext in [Vec::new(), vec![0u8], vec![7u8; 15], vec![8u8; 16]] {
        let header = header(16, 1);
        let sealed = encrypt_container(&key(), &header, &plaintext).unwrap();
        assert_eq!(sealed.len() as u64, container_stored_size(plaintext.len() as u64, 16).unwrap());
        assert_eq!(
            sealed.len(),
            CONTAINER_HEADER_LEN
                + plaintext.len()
                + 16 * segment_count(plaintext.len() as u64, 16).unwrap() as usize
        );
        assert_eq!(decrypt_container(&key(), &sealed).unwrap(), plaintext);
    }
}

#[test]
fn multi_segment_plaintexts_round_trip_at_every_boundary() {
    for length in [17usize, 31, 32, 33, 47, 48, 49, 160, 1000] {
        let plaintext: Vec<u8> = (0..length).map(|index| (index % 251) as u8).collect();
        let header = header(16, 2);
        let sealed = encrypt_container(&key(), &header, &plaintext).unwrap();
        assert_eq!(decrypt_container(&key(), &sealed).unwrap(), plaintext, "length {length}");
    }
}

#[test]
fn the_header_and_content_fields_survive_the_round_trip() {
    let plaintext = vec![3u8; 40];
    let header = header(16, 3);
    let sealed = encrypt_container(&key(), &header, &plaintext).unwrap();
    let decoded = ContainerHeader::decode(&sealed).unwrap();
    assert_eq!(decoded.content_type(), ContainerContentType::Snapshot);
    assert_eq!(decoded.key_version(), KeyVersion(1));
    assert_eq!(decoded.segment_size(), 16);
    assert_eq!(decoded.binding_id(), &BindingId::from_bytes([0xCD; 16]));
    assert_eq!(decoded.binding_number(), 5);
    assert_eq!(decoded.nonce_prefix(), header.nonce_prefix());
}

#[test]
fn a_different_key_cannot_decrypt_the_container() {
    let sealed = encrypt_container(&key(), &header(16, 4), b"secret contents").unwrap();
    let other = SecretKey::from_bytes([0x78; 32]);
    assert_eq!(decrypt_container(&other, &sealed).unwrap_err(), Error::Aead);
}

#[test]
fn each_plaintext_byte_length_has_the_exact_stored_size() {
    for segment_size in [1u32, 2, 7, 64] {
        for length in [0usize, 1, 2, 63, 64, 65, 128, 129] {
            let plaintext = vec![9u8; length];
            let sealed = encrypt_container(&key(), &header(segment_size, 5), &plaintext).unwrap();
            assert_eq!(
                sealed.len() as u64,
                container_stored_size(length as u64, segment_size).unwrap()
            );
        }
    }
}

#[test]
fn the_pinned_container_matches_the_format_golden() {
    let plaintext = b"Unifs container fixture across three segments.";
    let header = ContainerHeader::new(
        ContainerContentType::File,
        KeyVersion(1),
        16,
        BindingId::from_bytes([0xCD; 16]),
        5,
        &mut FixedSeedRng::new(9),
    )
    .unwrap();
    let sealed = encrypt_container(&key(), &header, plaintext).unwrap();
    let golden = fixtures::hex(&fixtures::value("container_golden.hex", "container"));
    assert_eq!(sealed, golden);
    assert_eq!(decrypt_container(&key(), &golden).unwrap(), plaintext);
    assert_eq!(
        fixtures::value("container_golden.hex", "plaintext"),
        String::from_utf8(plaintext.to_vec()).unwrap()
    );
}
