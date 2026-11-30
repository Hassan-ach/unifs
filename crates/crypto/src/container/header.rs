use support::Rng;
use types::{BindingId, KeyVersion};

use crate::error::Error;

use super::geometry::validate_segment_size;
use super::{
    take_16, take_19, take_u32, take_u64, CONTAINER_HEADER_LEN, CONTAINER_NONCE_PREFIX_LEN,
    CONTAINER_VERSION, MAGIC,
};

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
    pub(super) segment_size: u32,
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
