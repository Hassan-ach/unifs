use crate::error::Error;
use crate::secret::SecretKey;

use ranges::seal_segment;
const MAGIC: &[u8; 4] = b"UNFC";
const CONTAINER_VERSION: u8 = 1;
const TAG_LEN: u64 = 16;

pub const CONTAINER_MAGIC: &[u8; 4] = MAGIC;
pub const CONTAINER_HEADER_LEN: usize = 57;
pub const CONTAINER_NONCE_PREFIX_LEN: usize = 19;
pub const MIN_SEGMENT_SIZE_BYTES: u32 = 1;
pub const MAX_SEGMENT_SIZE_BYTES: u32 = 16_777_216;

mod geometry;
mod header;
mod ranges;
mod streaming;

pub use geometry::{
    container_stored_size, segment_count, segment_plaintext_len, segments_covering,
    stored_range_for_segments,
};
pub use header::{ContainerContentType, ContainerHeader};
pub use ranges::{decrypt_segment, read_plaintext_range, read_plaintext_range_stored};
pub use streaming::{ContainerDecoder, ContainerEncoder};

pub(super) fn take_u32(bytes: &[u8], offset: usize) -> Result<u32, Error> {
    let slice = bytes.get(offset..offset + 4).ok_or(Error::Truncated)?;
    Ok(u32::from_be_bytes(slice.try_into().map_err(|_| Error::Truncated)?))
}

pub(super) fn take_u64(bytes: &[u8], offset: usize) -> Result<u64, Error> {
    let slice = bytes.get(offset..offset + 8).ok_or(Error::Truncated)?;
    Ok(u64::from_be_bytes(slice.try_into().map_err(|_| Error::Truncated)?))
}

pub(super) fn take_16(bytes: &[u8], offset: usize) -> Result<[u8; 16], Error> {
    let slice = bytes.get(offset..offset + 16).ok_or(Error::Truncated)?;
    slice.try_into().map_err(|_| Error::Truncated)
}

pub(super) fn take_19(
    bytes: &[u8],
    offset: usize,
) -> Result<[u8; CONTAINER_NONCE_PREFIX_LEN], Error> {
    let slice = bytes.get(offset..offset + CONTAINER_NONCE_PREFIX_LEN).ok_or(Error::Truncated)?;
    slice.try_into().map_err(|_| Error::Truncated)
}

pub fn encrypt_container(
    key: &SecretKey,
    header: &ContainerHeader,
    plaintext: &[u8],
) -> Result<Vec<u8>, Error> {
    let plaintext_len = u64::try_from(plaintext.len()).map_err(|_| Error::ContainerTooLarge)?;
    let count = segment_count(plaintext_len, header.segment_size)?;
    let stored = container_stored_size(plaintext_len, header.segment_size)?;
    let capacity = usize::try_from(stored).map_err(|_| Error::ContainerTooLarge)?;
    let header_bytes = header.encode();
    let mut object = Vec::with_capacity(capacity);
    object.extend_from_slice(&header_bytes);
    let segment_size =
        usize::try_from(header.segment_size).map_err(|_| Error::ContainerTooLarge)?;
    if plaintext.is_empty() {
        let ciphertext = seal_segment(key, header, &header_bytes, 0, true, plaintext)?;
        object.extend_from_slice(&ciphertext);
        return Ok(object);
    }
    for (index, chunk) in plaintext.chunks(segment_size).enumerate() {
        let segment_index = u64::try_from(index).map_err(|_| Error::ContainerTooLarge)?;
        let is_last = segment_index + 1 == count;
        let ciphertext = seal_segment(key, header, &header_bytes, segment_index, is_last, chunk)?;
        object.extend_from_slice(&ciphertext);
    }
    Ok(object)
}

pub fn decrypt_container(key: &SecretKey, object: &[u8]) -> Result<Vec<u8>, Error> {
    let header = ContainerHeader::decode(object)?;
    let ciphertext = object.get(CONTAINER_HEADER_LEN..).ok_or(Error::Truncated)?;
    if ciphertext.len() < TAG_LEN as usize {
        return Err(Error::Truncated);
    }
    let stride = usize::try_from(u64::from(header.segment_size) + TAG_LEN)
        .map_err(|_| Error::ContainerTooLarge)?;
    let mut plaintext = Vec::with_capacity(ciphertext.len());
    let mut position = 0usize;
    let mut index = 0u64;
    while position < ciphertext.len() {
        let remaining = ciphertext.len() - position;
        let (segment_len, is_last) =
            if remaining > stride { (stride, false) } else { (remaining, true) };
        if is_last && segment_len > stride {
            return Err(Error::SegmentLength);
        }
        let segment =
            ciphertext.get(position..position + segment_len).ok_or(Error::SegmentLength)?;
        let chunk = decrypt_segment(key, &header, index, is_last, segment)?;
        plaintext.extend_from_slice(&chunk);
        position += segment_len;
        index += 1;
    }
    if index == 0 {
        return Err(Error::SegmentOrder);
    }
    Ok(plaintext)
}
