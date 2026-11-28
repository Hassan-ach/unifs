#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use unifs_crypto::{
    container_stored_size, encrypt_container, ContainerContentType, ContainerDecoder,
    ContainerEncoder, ContainerHeader, Error, SecretKey,
};
use unifs_support::test_util::FixedSeedRng;
use unifs_types::{BindingId, KeyVersion};

fn header(segment_size: u32, seed: u64) -> ContainerHeader {
    ContainerHeader::new(
        ContainerContentType::File,
        KeyVersion(1),
        segment_size,
        BindingId::from_bytes([0x5A; 16]),
        0,
        &mut FixedSeedRng::new(seed),
    )
    .unwrap()
}

fn key() -> SecretKey {
    SecretKey::from_bytes([0x31; 32])
}

fn plaintext(length: usize) -> Vec<u8> {
    (0..length).map(|index| (index % 251) as u8).collect()
}

fn streamed(plaintext: &[u8], segments: &[usize], header: &ContainerHeader) -> Vec<u8> {
    let mut encoder = ContainerEncoder::new(key().duplicate(), header.clone());
    let mut object = Vec::new();
    let mut position = 0usize;
    for length in segments {
        let end = (position + length).min(plaintext.len());
        object.extend_from_slice(&encoder.push(&plaintext[position..end]).unwrap());
        position = end;
    }
    if position < plaintext.len() {
        object.extend_from_slice(&encoder.push(&plaintext[position..]).unwrap());
    }
    object.extend_from_slice(&encoder.finish().unwrap());
    object
}

#[test]
fn streamed_encoding_matches_the_whole_buffer_encoding_at_every_boundary() {
    for length in [0usize, 1, 15, 16, 17, 31, 32, 33, 48, 49, 160] {
        let header = header(16, 11);
        let bytes = plaintext(length);
        let buffered = encrypt_container(&key().duplicate(), &header, &bytes).unwrap();
        let streamed = streamed(&bytes, &[1, 7, 3, 64], &header);
        assert_eq!(streamed, buffered, "length {length}");
        assert_eq!(
            streamed.len() as u64,
            container_stored_size(length as u64, 16).unwrap(),
            "length {length}"
        );
    }
}

#[test]
fn streamed_decoding_recovers_plaintext_split_across_arbitrary_chunks() {
    for length in [0usize, 1, 16, 33, 1000] {
        let bytes = plaintext(length);
        let object = encrypt_container(&key().duplicate(), &header(16, 12), &bytes).unwrap();
        for chunk in [1usize, 7, 16, 33] {
            let mut decoder = ContainerDecoder::new(key().duplicate());
            let mut decoded = Vec::new();
            for part in object.chunks(chunk) {
                decoded.extend_from_slice(&decoder.push(part).unwrap());
            }
            decoded.extend_from_slice(&decoder.finish().unwrap());
            assert_eq!(decoded, bytes, "length {length} chunk {chunk}");
        }
    }
}

#[test]
fn the_decoder_reports_the_header_before_the_first_segment() {
    let bytes = plaintext(40);
    let header = header(16, 13);
    let object = encrypt_container(&key().duplicate(), &header, &bytes).unwrap();
    let mut decoder = ContainerDecoder::new(key().duplicate());
    assert!(decoder.push(&object[..8]).unwrap().is_empty());
    assert!(decoder.header().is_none());
    let decoded = decoder.push(&object[8..]).unwrap();
    assert_eq!(decoder.header().unwrap().binding_id(), header.binding_id());
    assert_eq!(decoded, bytes[..32]);
    assert_eq!(decoder.finish().unwrap(), bytes[32..]);
}

#[test]
fn a_tampered_segment_is_rejected_while_streaming() {
    let bytes = plaintext(40);
    let mut object = encrypt_container(&key().duplicate(), &header(16, 14), &bytes).unwrap();
    let last = object.len() - 1;
    object[last] ^= 0x01;
    let mut decoder = ContainerDecoder::new(key().duplicate());
    let mut result = decoder.push(&object[..20]);
    if result.is_ok() {
        result = decoder.push(&object[20..]);
    }
    if result.is_ok() {
        result = decoder.finish();
    }
    assert_eq!(result.unwrap_err(), Error::Aead);
}

#[test]
fn a_truncated_stream_is_rejected_at_finish() {
    let object = encrypt_container(&key().duplicate(), &header(16, 15), b"contents").unwrap();
    let mut decoder = ContainerDecoder::new(key().duplicate());
    assert!(decoder.push(&object[..object.len() - 10]).unwrap().is_empty());
    assert_eq!(decoder.finish().unwrap_err(), Error::SegmentLength);
}

#[test]
fn a_finished_encoder_refuses_more_plaintext() {
    let mut encoder = ContainerEncoder::new(key().duplicate(), header(16, 16));
    encoder.finish().unwrap();
    assert_eq!(encoder.push(b"late").unwrap_err(), Error::SegmentOrder);
    assert_eq!(encoder.finish().unwrap_err(), Error::SegmentOrder);
}

#[test]
fn a_finished_decoder_refuses_more_stored_bytes() {
    let object = encrypt_container(&key().duplicate(), &header(16, 17), b"body").unwrap();
    let mut decoder = ContainerDecoder::new(key().duplicate());
    decoder.push(&object).unwrap();
    decoder.finish().unwrap();
    assert_eq!(decoder.push(&object).unwrap_err(), Error::SegmentOrder);
    assert_eq!(decoder.finish().unwrap_err(), Error::SegmentOrder);
}
