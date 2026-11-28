use unifs_support::Rng;
use unifs_types::{BindingId, KeyVersion};

use crate::aead;
use crate::error::Error;
use crate::secret::SecretKey;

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

pub struct ContainerEncoder {
    key: SecretKey,
    header: ContainerHeader,
    header_bytes: [u8; CONTAINER_HEADER_LEN],
    pending: Vec<u8>,
    next_index: u64,
    emitted_header: bool,
    finished: bool,
}

impl ContainerEncoder {
    #[must_use]
    pub fn new(key: SecretKey, header: ContainerHeader) -> Self {
        let header_bytes = header.encode();
        Self {
            key,
            header,
            header_bytes,
            pending: Vec::new(),
            next_index: 0,
            emitted_header: false,
            finished: false,
        }
    }

    #[must_use]
    pub fn header(&self) -> &ContainerHeader {
        &self.header
    }

    pub fn push(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, Error> {
        if self.finished {
            return Err(Error::SegmentOrder);
        }
        let segment_size =
            usize::try_from(self.header.segment_size).map_err(|_| Error::ContainerTooLarge)?;
        self.pending.extend_from_slice(plaintext);
        let mut object = self.take_header();
        while self.pending.len() > segment_size {
            let rest = self.pending.split_off(segment_size);
            let segment = core::mem::replace(&mut self.pending, rest);
            let index = self.next_index;
            let ciphertext =
                seal_segment(&self.key, &self.header, &self.header_bytes, index, false, &segment)?;
            self.next_index = self.next_index.checked_add(1).ok_or(Error::ContainerTooLarge)?;
            object.extend_from_slice(&ciphertext);
        }
        Ok(object)
    }

    pub fn finish(&mut self) -> Result<Vec<u8>, Error> {
        if self.finished {
            return Err(Error::SegmentOrder);
        }
        self.finished = true;
        let mut object = self.take_header();
        let segment = core::mem::take(&mut self.pending);
        let index = self.next_index;
        let ciphertext =
            seal_segment(&self.key, &self.header, &self.header_bytes, index, true, &segment)?;
        self.next_index = self.next_index.checked_add(1).ok_or(Error::ContainerTooLarge)?;
        object.extend_from_slice(&ciphertext);
        Ok(object)
    }

    fn take_header(&mut self) -> Vec<u8> {
        if self.emitted_header {
            Vec::new()
        } else {
            self.emitted_header = true;
            self.header_bytes.to_vec()
        }
    }
}

pub struct ContainerDecoder {
    key: SecretKey,
    header: Option<ContainerHeader>,
    buffer: Vec<u8>,
    next_index: u64,
    finished: bool,
}

impl ContainerDecoder {
    #[must_use]
    pub fn new(key: SecretKey) -> Self {
        Self { key, header: None, buffer: Vec::new(), next_index: 0, finished: false }
    }

    #[must_use]
    pub fn header(&self) -> Option<&ContainerHeader> {
        self.header.as_ref()
    }

    pub fn push(&mut self, stored: &[u8]) -> Result<Vec<u8>, Error> {
        if self.finished {
            return Err(Error::SegmentOrder);
        }
        self.buffer.extend_from_slice(stored);
        if self.header.is_none() {
            if self.buffer.len() < CONTAINER_HEADER_LEN {
                return Ok(Vec::new());
            }
            let header = ContainerHeader::decode(&self.buffer)?;
            let body = self.buffer.split_off(CONTAINER_HEADER_LEN);
            self.buffer = body;
            self.header = Some(header);
        }
        let header = self.header.clone().ok_or(Error::Truncated)?;
        let stride = usize::try_from(u64::from(header.segment_size) + TAG_LEN)
            .map_err(|_| Error::ContainerTooLarge)?;
        let mut plaintext = Vec::new();
        while self.buffer.len() > stride {
            let rest = self.buffer.split_off(stride);
            let segment = core::mem::replace(&mut self.buffer, rest);
            let chunk = decrypt_segment(&self.key, &header, self.next_index, false, &segment)?;
            self.next_index = self.next_index.checked_add(1).ok_or(Error::ContainerTooLarge)?;
            plaintext.extend_from_slice(&chunk);
        }
        Ok(plaintext)
    }

    pub fn finish(&mut self) -> Result<Vec<u8>, Error> {
        if self.finished {
            return Err(Error::SegmentOrder);
        }
        self.finished = true;
        let header = self.header.clone().ok_or(Error::Truncated)?;
        if self.buffer.is_empty() {
            return Err(Error::Truncated);
        }
        let segment = core::mem::take(&mut self.buffer);
        let chunk = decrypt_segment(&self.key, &header, self.next_index, true, &segment)?;
        self.next_index = self.next_index.checked_add(1).ok_or(Error::ContainerTooLarge)?;
        Ok(chunk)
    }
}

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

fn seal_segment(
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
