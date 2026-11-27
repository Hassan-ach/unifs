use unifs_support::Rng;
use unifs_types::{BindingId, KeyVersion};

use crate::error::Error;

const MAGIC: &[u8; 4] = b"UNFC";
const CONTAINER_VERSION: u8 = 1;
const TAG_LEN: u64 = 16;

pub const CONTAINER_MAGIC: &[u8; 4] = MAGIC;
pub const CONTAINER_HEADER_LEN: usize = 57;
pub const CONTAINER_NONCE_PREFIX_LEN: usize = 19;
pub const MIN_SEGMENT_SIZE_BYTES: u32 = 1;
pub const MAX_SEGMENT_SIZE_BYTES: u32 = 16_777_216;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContainerContentType {
    File,
    Snapshot,
    ChangeRecord,
}

impl ContainerContentType {
    #[must_use]
    pub fn as_u8(self) -> u8 {
        match self {
            Self::File => 1,
            Self::Snapshot => 2,
            Self::ChangeRecord => 3,
        }
    }

    pub fn from_u8(value: u8) -> Result<Self, Error> {
        match value {
            1 => Ok(Self::File),
            2 => Ok(Self::Snapshot),
            3 => Ok(Self::ChangeRecord),
            _ => Err(Error::ContentType),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContainerHeader {
    content_type: ContainerContentType,
    key_version: KeyVersion,
    segment_size: u32,
    binding_id: BindingId,
    binding_number: u64,
    nonce_prefix: [u8; CONTAINER_NONCE_PREFIX_LEN],
}

impl ContainerHeader {
    pub fn new(
        content_type: ContainerContentType,
        key_version: KeyVersion,
        segment_size: u32,
        binding_id: BindingId,
        binding_number: u64,
        rng: &mut impl Rng,
    ) -> Result<Self, Error> {
        validate_segment_size(segment_size)?;
        if key_version.0 == 0 {
            return Err(Error::KeyVersion);
        }
        let mut nonce_prefix = [0u8; CONTAINER_NONCE_PREFIX_LEN];
        rng.fill_bytes(&mut nonce_prefix)?;
        Ok(Self {
            content_type,
            key_version,
            segment_size,
            binding_id,
            binding_number,
            nonce_prefix,
        })
    }

    #[must_use]
    pub fn encode(&self) -> [u8; CONTAINER_HEADER_LEN] {
        let mut bytes = Vec::with_capacity(CONTAINER_HEADER_LEN);
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&[CONTAINER_VERSION, self.content_type.as_u8()]);
        bytes.extend_from_slice(&self.key_version.0.to_be_bytes());
        bytes.extend_from_slice(&self.segment_size.to_be_bytes());
        bytes.extend_from_slice(self.binding_id.as_bytes());
        bytes.extend_from_slice(&self.binding_number.to_be_bytes());
        bytes.extend_from_slice(&self.nonce_prefix);
        let mut header = [0u8; CONTAINER_HEADER_LEN];
        if let Ok(encoded) = <[u8; CONTAINER_HEADER_LEN]>::try_from(bytes) {
            header = encoded;
        }
        header
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() < CONTAINER_HEADER_LEN {
            return Err(Error::Truncated);
        }
        let magic = bytes.get(..4).ok_or(Error::Truncated)?;
        if magic != MAGIC {
            return Err(Error::Magic);
        }
        let version = bytes.get(4).copied().ok_or(Error::Truncated)?;
        if version != CONTAINER_VERSION {
            return Err(Error::FormatVersion);
        }
        let content_type =
            ContainerContentType::from_u8(bytes.get(5).copied().ok_or(Error::Truncated)?)?;
        let key_version = KeyVersion(take_u32(bytes, 6)?);
        if key_version.0 == 0 {
            return Err(Error::KeyVersion);
        }
        let segment_size = take_u32(bytes, 10)?;
        validate_segment_size(segment_size)?;
        let binding_id = BindingId::from_bytes(take_16(bytes, 14)?);
        let binding_number = take_u64(bytes, 30)?;
        let nonce_prefix = take_19(bytes, 38)?;
        Ok(Self {
            content_type,
            key_version,
            segment_size,
            binding_id,
            binding_number,
            nonce_prefix,
        })
    }

    #[must_use]
    pub fn content_type(&self) -> ContainerContentType {
        self.content_type
    }

    #[must_use]
    pub fn key_version(&self) -> KeyVersion {
        self.key_version
    }

    #[must_use]
    pub fn segment_size(&self) -> u32 {
        self.segment_size
    }

    #[must_use]
    pub fn binding_id(&self) -> &BindingId {
        &self.binding_id
    }

    #[must_use]
    pub fn binding_number(&self) -> u64 {
        self.binding_number
    }

    #[must_use]
    pub fn nonce_prefix(&self) -> &[u8; CONTAINER_NONCE_PREFIX_LEN] {
        &self.nonce_prefix
    }

    pub fn verify_binding(
        &self,
        content_type: ContainerContentType,
        binding_id: BindingId,
        binding_number: u64,
    ) -> Result<(), Error> {
        if self.content_type == content_type
            && self.binding_id == binding_id
            && self.binding_number == binding_number
        {
            Ok(())
        } else {
            Err(Error::Binding)
        }
    }
}

pub fn segment_count(plaintext_len: u64, segment_size: u32) -> Result<u64, Error> {
    validate_segment_size(segment_size)?;
    let size = u64::from(segment_size);
    let count = if plaintext_len == 0 {
        1
    } else {
        plaintext_len.checked_add(size - 1).ok_or(Error::ContainerTooLarge)? / size
    };
    if count > u64::from(u32::MAX) + 1 {
        return Err(Error::ContainerTooLarge);
    }
    Ok(count)
}

pub fn container_stored_size(plaintext_len: u64, segment_size: u32) -> Result<u64, Error> {
    let count = segment_count(plaintext_len, segment_size)?;
    let tags = count.checked_mul(TAG_LEN).ok_or(Error::ContainerTooLarge)?;
    let total = (CONTAINER_HEADER_LEN as u64)
        .checked_add(plaintext_len)
        .and_then(|value| value.checked_add(tags))
        .ok_or(Error::ContainerTooLarge)?;
    Ok(total)
}

pub fn segment_plaintext_len(
    plaintext_len: u64,
    segment_index: u64,
    segment_size: u32,
) -> Result<u64, Error> {
    let count = segment_count(plaintext_len, segment_size)?;
    if segment_index >= count {
        return Err(Error::SegmentOrder);
    }
    if segment_index + 1 < count {
        return Ok(u64::from(segment_size));
    }
    let offset = segment_index.checked_mul(u64::from(segment_size)).ok_or(Error::SegmentOrder)?;
    plaintext_len.checked_sub(offset).ok_or(Error::SegmentOrder)
}

pub fn segments_covering(
    start: u64,
    length: u64,
    plaintext_len: u64,
    segment_size: u32,
) -> Result<Option<(u64, u64)>, Error> {
    if length == 0 {
        if start > plaintext_len {
            return Err(Error::SegmentOrder);
        }
        return Ok(None);
    }
    let end = start.checked_add(length).ok_or(Error::SegmentOrder)?;
    if end > plaintext_len {
        return Err(Error::SegmentOrder);
    }
    let size = u64::from(segment_size);
    if size == 0 {
        return Err(Error::SegmentSize);
    }
    let first = start / size;
    let last = (end - 1) / size;
    let count = segment_count(plaintext_len, segment_size)?;
    if last >= count {
        return Err(Error::SegmentOrder);
    }
    Ok(Some((first, last)))
}

pub fn stored_range_for_segments(
    first: u64,
    last: u64,
    plaintext_len: u64,
    segment_size: u32,
) -> Result<(u64, u64), Error> {
    let count = segment_count(plaintext_len, segment_size)?;
    if first > last || last >= count {
        return Err(Error::SegmentOrder);
    }
    let stride = u64::from(segment_size).checked_add(TAG_LEN).ok_or(Error::ContainerTooLarge)?;
    let offset = first
        .checked_mul(stride)
        .and_then(|value| value.checked_add(CONTAINER_HEADER_LEN as u64))
        .ok_or(Error::ContainerTooLarge)?;
    let spanned = last
        .checked_sub(first)
        .and_then(|value| value.checked_mul(stride))
        .ok_or(Error::ContainerTooLarge)?;
    let last_plaintext = segment_plaintext_len(plaintext_len, last, segment_size)?;
    let length = spanned
        .checked_add(last_plaintext)
        .and_then(|value| value.checked_add(TAG_LEN))
        .ok_or(Error::ContainerTooLarge)?;
    Ok((offset, length))
}

fn validate_segment_size(segment_size: u32) -> Result<(), Error> {
    if (MIN_SEGMENT_SIZE_BYTES..=MAX_SEGMENT_SIZE_BYTES).contains(&segment_size) {
        Ok(())
    } else {
        Err(Error::SegmentSize)
    }
}

fn take_u32(bytes: &[u8], offset: usize) -> Result<u32, Error> {
    let slice = bytes.get(offset..offset + 4).ok_or(Error::Truncated)?;
    Ok(u32::from_be_bytes(slice.try_into().map_err(|_| Error::Truncated)?))
}

fn take_u64(bytes: &[u8], offset: usize) -> Result<u64, Error> {
    let slice = bytes.get(offset..offset + 8).ok_or(Error::Truncated)?;
    Ok(u64::from_be_bytes(slice.try_into().map_err(|_| Error::Truncated)?))
}

fn take_16(bytes: &[u8], offset: usize) -> Result<[u8; 16], Error> {
    let slice = bytes.get(offset..offset + 16).ok_or(Error::Truncated)?;
    slice.try_into().map_err(|_| Error::Truncated)
}

fn take_19(bytes: &[u8], offset: usize) -> Result<[u8; CONTAINER_NONCE_PREFIX_LEN], Error> {
    let slice = bytes.get(offset..offset + CONTAINER_NONCE_PREFIX_LEN).ok_or(Error::Truncated)?;
    slice.try_into().map_err(|_| Error::Truncated)
}
