use crate::aead;
use crate::error::Error;
use crate::secret::SecretKey;

use super::geometry::{
    container_stored_size, segment_count, segment_plaintext_len, segments_covering,
    stored_range_for_segments,
};
use super::header::ContainerHeader;
use super::{CONTAINER_NONCE_PREFIX_LEN, TAG_LEN};

pub fn decrypt_segment(
    key: &SecretKey,
    header: &ContainerHeader,
    segment_index: u64,
    is_last: bool,
    segment_ciphertext: &[u8],
) -> Result<Vec<u8>, Error> {
    let stride = usize::try_from(u64::from(header.segment_size) + TAG_LEN)
        .map_err(|_| Error::ContainerTooLarge)?;
    let valid_length = if is_last {
        segment_ciphertext.len() >= TAG_LEN as usize && segment_ciphertext.len() <= stride
    } else {
        segment_ciphertext.len() == stride
    };
    if !valid_length {
        return Err(Error::SegmentLength);
    }
    let nonce = stream_nonce(header.nonce_prefix(), segment_index, is_last)?;
    let header_bytes = header.encode();
    aead::open(key, &nonce, &header_bytes, segment_ciphertext)
}

pub(super) fn seal_segment(
    key: &SecretKey,
    header: &ContainerHeader,
    header_bytes: &[u8],
    segment_index: u64,
    is_last: bool,
    plaintext: &[u8],
) -> Result<Vec<u8>, Error> {
    let nonce = stream_nonce(header.nonce_prefix(), segment_index, is_last)?;
    aead::seal(key, &nonce, header_bytes, plaintext)
}

fn stream_nonce(
    prefix: &[u8; CONTAINER_NONCE_PREFIX_LEN],
    segment_index: u64,
    is_last: bool,
) -> Result<[u8; 24], Error> {
    let counter = u32::try_from(segment_index).map_err(|_| Error::ContainerTooLarge)?;
    let mut nonce = [0u8; 24];
    let (prefix_slot, rest) = nonce.split_at_mut(CONTAINER_NONCE_PREFIX_LEN);
    prefix_slot.copy_from_slice(prefix);
    let (counter_slot, flag_slot) = rest.split_at_mut(4);
    counter_slot.copy_from_slice(&counter.to_be_bytes());
    flag_slot.copy_from_slice(&[u8::from(is_last)]);
    Ok(nonce)
}

pub fn read_plaintext_range(
    key: &SecretKey,
    header: &ContainerHeader,
    plaintext_len: u64,
    object: &[u8],
    start: u64,
    length: u64,
) -> Result<Vec<u8>, Error> {
    let decoded = ContainerHeader::decode(object)?;
    if &decoded != header {
        return Err(Error::Binding);
    }
    let expected = container_stored_size(plaintext_len, header.segment_size)?;
    if u64::try_from(object.len()).map_err(|_| Error::ContainerTooLarge)? != expected {
        return Err(Error::SegmentOrder);
    }
    read_plaintext_range_stored(key, header, plaintext_len, 0, object, start, length)
}

pub fn read_plaintext_range_stored(
    key: &SecretKey,
    header: &ContainerHeader,
    plaintext_len: u64,
    stored_start: u64,
    stored: &[u8],
    start: u64,
    length: u64,
) -> Result<Vec<u8>, Error> {
    let covering = segments_covering(start, length, plaintext_len, header.segment_size)?;
    let Some((first, last)) = covering else {
        return Ok(Vec::new());
    };
    let (offset, region_len) =
        stored_range_for_segments(first, last, plaintext_len, header.segment_size)?;
    let relative = offset.checked_sub(stored_start).ok_or(Error::Truncated)?;
    let region_start = usize::try_from(relative).map_err(|_| Error::ContainerTooLarge)?;
    let region_end = region_start
        .checked_add(usize::try_from(region_len).map_err(|_| Error::ContainerTooLarge)?)
        .ok_or(Error::ContainerTooLarge)?;
    let region = stored.get(region_start..region_end).ok_or(Error::Truncated)?;
    let count = segment_count(plaintext_len, header.segment_size)?;
    let mut covering_plaintext = Vec::with_capacity(region.len());
    let mut position = 0usize;
    for index in first..=last {
        let plain = segment_plaintext_len(plaintext_len, index, header.segment_size)?;
        let segment_len = usize::try_from(plain + TAG_LEN).map_err(|_| Error::ContainerTooLarge)?;
        let segment = region.get(position..position + segment_len).ok_or(Error::SegmentLength)?;
        let is_last = index + 1 == count;
        let chunk = decrypt_segment(key, header, index, is_last, segment)?;
        covering_plaintext.extend_from_slice(&chunk);
        position += segment_len;
    }
    let first_offset =
        first.checked_mul(u64::from(header.segment_size)).ok_or(Error::SegmentOrder)?;
    let relative_start = start.checked_sub(first_offset).ok_or(Error::SegmentOrder)?;
    let relative_start = usize::try_from(relative_start).map_err(|_| Error::SegmentOrder)?;
    let needed = usize::try_from(length).map_err(|_| Error::SegmentOrder)?;
    let end = relative_start.checked_add(needed).ok_or(Error::SegmentOrder)?;
    covering_plaintext.get(relative_start..end).map(<[u8]>::to_vec).ok_or(Error::SegmentOrder)
}
