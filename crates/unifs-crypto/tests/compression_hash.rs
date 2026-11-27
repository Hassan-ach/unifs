#![allow(clippy::indexing_slicing)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod fixtures;

use unifs_crypto::{
    compress_vault_object, decompress_vault_object, hash_stored_bytes, StoredBytesHasher,
};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn blake3_matches_the_published_known_answer_vectors() {
    assert_eq!(hex(&hash_stored_bytes(b"").digest), fixtures::value("blake3_vectors.txt", "empty"));
    assert_eq!(
        hex(&hash_stored_bytes(b"abc").digest),
        fixtures::value("blake3_vectors.txt", "abc")
    );
    assert_eq!(hash_stored_bytes(b"abc").digest.len(), 32);
}

#[test]
fn the_default_hasher_matches_the_empty_hash() {
    assert_eq!(
        unifs_crypto::StoredBytesHasher::default().finalize().digest,
        hash_stored_bytes(b"").digest
    );
}

#[test]
fn the_incremental_hasher_equals_the_one_shot_hash() {
    let data = b"stored bytes hashed while streaming in the storage engine";
    let expected = hash_stored_bytes(data);
    for split in [0usize, 1, 7, data.len() - 1, data.len()] {
        let mut hasher = StoredBytesHasher::new();
        let (left, right) = data.split_at(split);
        hasher.update(left);
        hasher.update(right);
        assert_eq!(hasher.finalize().digest, expected.digest, "split {split}");
    }
}

#[test]
fn vault_objects_round_trip_at_each_boundary_compression_level() {
    let data: Vec<u8> = (0..20_000).map(|index| (index % 7) as u8).collect();
    for level in [1i32, 3, 22] {
        let compressed = compress_vault_object(&data, level).unwrap();
        assert!(compressed.len() < data.len());
        let restored = decompress_vault_object(&compressed, data.len()).unwrap();
        assert_eq!(restored, data, "level {level}");
    }
}

#[test]
fn compression_rejects_levels_outside_one_to_twenty_two() {
    for level in [0i32, -1, 23, i32::MAX, i32::MIN] {
        assert_eq!(
            compress_vault_object(b"data", level).unwrap_err().code(),
            "crypto.integrity.compression_level",
            "level {level}"
        );
    }
}

#[test]
fn decompression_honours_the_caller_bound_exactly() {
    let data = vec![0x41u8; 4096];
    let compressed = compress_vault_object(&data, 3).unwrap();
    assert_eq!(decompress_vault_object(&compressed, data.len()).unwrap().len(), data.len());
    assert_eq!(
        decompress_vault_object(&compressed, data.len() - 1).unwrap_err().code(),
        "crypto.integrity.compression_bound"
    );
}

#[test]
fn a_corrupt_or_truncated_compressed_stream_is_rejected() {
    let compressed = compress_vault_object(b"vault snapshot bytes", 3).unwrap();
    let mut bad_header = compressed.clone();
    bad_header[0] = 0;
    assert_eq!(
        decompress_vault_object(&bad_header, 1024).unwrap_err().code(),
        "crypto.integrity.compression"
    );
    assert_eq!(
        decompress_vault_object(&compressed[..compressed.len() - 2], 1024).unwrap_err().code(),
        "crypto.integrity.compression"
    );
}

#[test]
fn empty_and_incompressible_inputs_round_trip() {
    assert_eq!(
        decompress_vault_object(&compress_vault_object(b"", 3).unwrap(), 0).unwrap(),
        Vec::<u8>::new()
    );
    let random: Vec<u8> =
        (0..512u32).map(|value| (value.wrapping_mul(2654435761) >> 13) as u8).collect();
    let compressed = compress_vault_object(&random, 1).unwrap();
    assert_eq!(decompress_vault_object(&compressed, random.len()).unwrap(), random);
}
