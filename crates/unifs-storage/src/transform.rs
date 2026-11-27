use unifs_crypto::{
    container_stored_size, decrypt_container, encrypt_container, read_plaintext_range,
    segments_covering, stored_range_for_segments, ContainerContentType, ContainerHeader, SecretKey,
    StoredBytesHasher,
};
use unifs_support::Rng;
use unifs_types::{AppHash, BindingId, EncryptionMode, FileId, KeyVersion};

use crate::error::Error;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectProfile {
    pub file_id: FileId,
    pub key_version: KeyVersion,
    pub encryption_mode: EncryptionMode,
    pub segment_size: u32,
    pub plaintext_size: u64,
}

pub struct EncodeRequest<'a> {
    pub profile: &'a ObjectProfile,
    pub key: Option<&'a SecretKey>,
    pub plaintext: &'a [u8],
}

pub trait CryptoTransform: Send + Sync {
    fn stored_size(&self, profile: &ObjectProfile) -> Result<u64, Error>;

    fn encode(&self, request: EncodeRequest<'_>, rng: &mut dyn Rng) -> Result<Vec<u8>, Error>;

    fn decode(
        &self,
        profile: &ObjectProfile,
        key: Option<&SecretKey>,
        stored: &[u8],
    ) -> Result<Vec<u8>, Error>;

    fn decode_range(
        &self,
        profile: &ObjectProfile,
        key: Option<&SecretKey>,
        stored: &[u8],
        start: u64,
        length: u64,
    ) -> Result<Vec<u8>, Error>;

    fn stored_range(
        &self,
        profile: &ObjectProfile,
        start: u64,
        length: u64,
    ) -> Result<(u64, u64), Error>;
}

pub trait StoredHasher {
    fn update(&mut self, bytes: &[u8]);

    fn finish(self: Box<Self>) -> AppHash;
}

pub trait HasherFactory: Send + Sync {
    fn hasher(&self) -> Box<dyn StoredHasher>;
}

pub struct Blake3HasherFactory;

struct Blake3Hasher {
    inner: StoredBytesHasher,
}

impl StoredHasher for Blake3Hasher {
    fn update(&mut self, bytes: &[u8]) {
        self.inner.update(bytes);
    }

    fn finish(self: Box<Self>) -> AppHash {
        self.inner.finalize()
    }
}

impl HasherFactory for Blake3HasherFactory {
    fn hasher(&self) -> Box<dyn StoredHasher> {
        Box::new(Blake3Hasher { inner: StoredBytesHasher::new() })
    }
}

pub fn hash_bytes(factory: &dyn HasherFactory, bytes: &[u8]) -> AppHash {
    let mut hasher = factory.hasher();
    hasher.update(bytes);
    hasher.finish()
}

pub struct ContainerTransform;

struct RngRef<'a>(&'a mut dyn Rng);

impl Rng for RngRef<'_> {
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), unifs_support::Error> {
        self.0.fill_bytes(dest)
    }
}

fn binding_for(file_id: &FileId) -> BindingId {
    BindingId::from_bytes(file_id.wire_bytes())
}

fn require_key(key: Option<&SecretKey>) -> Result<&SecretKey, Error> {
    key.ok_or(Error::MissingKey)
}

impl CryptoTransform for ContainerTransform {
    fn stored_size(&self, profile: &ObjectProfile) -> Result<u64, Error> {
        match profile.encryption_mode {
            EncryptionMode::Plain => Ok(profile.plaintext_size),
            EncryptionMode::Encrypted => {
                Ok(container_stored_size(profile.plaintext_size, profile.segment_size)?)
            }
        }
    }

    fn encode(&self, request: EncodeRequest<'_>, rng: &mut dyn Rng) -> Result<Vec<u8>, Error> {
        let actual = u64::try_from(request.plaintext.len()).map_err(|_| Error::InvalidLayout)?;
        if actual != request.profile.plaintext_size {
            return Err(Error::InvalidLayout);
        }
        match request.profile.encryption_mode {
            EncryptionMode::Plain => Ok(request.plaintext.to_vec()),
            EncryptionMode::Encrypted => {
                let key = require_key(request.key)?;
                let mut adapter = RngRef(rng);
                let header = ContainerHeader::new(
                    ContainerContentType::File,
                    request.profile.key_version,
                    request.profile.segment_size,
                    binding_for(&request.profile.file_id),
                    0,
                    &mut adapter,
                )?;
                Ok(encrypt_container(key, &header, request.plaintext)?)
            }
        }
    }

    fn decode(
        &self,
        profile: &ObjectProfile,
        key: Option<&SecretKey>,
        stored: &[u8],
    ) -> Result<Vec<u8>, Error> {
        match profile.encryption_mode {
            EncryptionMode::Plain => {
                let actual = u64::try_from(stored.len()).map_err(|_| Error::InvalidLayout)?;
                if actual != profile.plaintext_size {
                    return Err(Error::StoredSizeMismatch {
                        expected: profile.plaintext_size,
                        actual,
                    });
                }
                Ok(stored.to_vec())
            }
            EncryptionMode::Encrypted => {
                let key = require_key(key)?;
                let header = ContainerHeader::decode(stored)?;
                header.verify_binding(
                    ContainerContentType::File,
                    binding_for(&profile.file_id),
                    0,
                )?;
                let plaintext = decrypt_container(key, stored)?;
                let actual = u64::try_from(plaintext.len()).map_err(|_| Error::InvalidLayout)?;
                if actual != profile.plaintext_size {
                    return Err(Error::StoredSizeMismatch {
                        expected: profile.plaintext_size,
                        actual,
                    });
                }
                Ok(plaintext)
            }
        }
    }

    fn decode_range(
        &self,
        profile: &ObjectProfile,
        key: Option<&SecretKey>,
        stored: &[u8],
        start: u64,
        length: u64,
    ) -> Result<Vec<u8>, Error> {
        let end = start.checked_add(length).ok_or(Error::InvalidLayout)?;
        if end > profile.plaintext_size {
            return Err(Error::InvalidLayout);
        }
        match profile.encryption_mode {
            EncryptionMode::Plain => {
                let region_start = usize::try_from(start).map_err(|_| Error::InvalidLayout)?;
                let region_end = usize::try_from(end).map_err(|_| Error::InvalidLayout)?;
                stored.get(region_start..region_end).map(<[u8]>::to_vec).ok_or(
                    Error::DownloadShort {
                        expected: profile.plaintext_size,
                        actual: u64::try_from(stored.len()).unwrap_or(u64::MAX),
                    },
                )
            }
            EncryptionMode::Encrypted => {
                let key = require_key(key)?;
                let header = ContainerHeader::decode(stored)?;
                header.verify_binding(
                    ContainerContentType::File,
                    binding_for(&profile.file_id),
                    0,
                )?;
                Ok(read_plaintext_range(
                    key,
                    &header,
                    profile.plaintext_size,
                    stored,
                    start,
                    length,
                )?)
            }
        }
    }

    fn stored_range(
        &self,
        profile: &ObjectProfile,
        start: u64,
        length: u64,
    ) -> Result<(u64, u64), Error> {
        let end = start.checked_add(length).ok_or(Error::InvalidLayout)?;
        if end > profile.plaintext_size {
            return Err(Error::InvalidLayout);
        }
        if length == 0 {
            return Ok((start, 0));
        }
        match profile.encryption_mode {
            EncryptionMode::Plain => Ok((start, length)),
            EncryptionMode::Encrypted => {
                let Some((first, last)) =
                    segments_covering(start, length, profile.plaintext_size, profile.segment_size)?
                else {
                    return Ok((0, 0));
                };
                let (offset, region_length) = stored_range_for_segments(
                    first,
                    last,
                    profile.plaintext_size,
                    profile.segment_size,
                )?;
                Ok((offset, region_length))
            }
        }
    }
}
