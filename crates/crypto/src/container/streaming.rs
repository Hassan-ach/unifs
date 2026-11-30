use crate::error::Error;
use crate::secret::SecretKey;

use super::header::ContainerHeader;
use super::ranges::{decrypt_segment, seal_segment};
use super::{CONTAINER_HEADER_LEN, TAG_LEN};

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
