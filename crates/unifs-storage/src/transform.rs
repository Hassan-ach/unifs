use unifs_crypto::{
    container_stored_size, decrypt_container, encrypt_container, read_plaintext_range_stored,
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

pub struct StoredRange<'a> {
    pub header_prefix: &'a [u8],
    pub stored_start: u64,
    pub stored: &'a [u8],
    pub start: u64,
    pub length: u64,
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
        range: StoredRange<'_>,
    ) -> Result<Vec<u8>, Error>;

    fn stored_range(
        &self,
        profile: &ObjectProfile,
        start: u64,
        length: u64,
    ) -> Result<(u64, u64), Error>;

    fn encoder(
        &self,
        profile: &ObjectProfile,
        key: Option<&SecretKey>,
        rng: &mut dyn Rng,
    ) -> Result<Box<dyn ObjectEncoder>, Error>;

    fn decoder(
        &self,
        profile: &ObjectProfile,
        key: Option<&SecretKey>,
    ) -> Result<Box<dyn ObjectDecoder>, Error>;
}

pub trait ObjectEncoder {
    fn push(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, Error>;

    fn finish(&mut self) -> Result<Vec<u8>, Error>;
}

pub trait ObjectDecoder {
    fn push(&mut self, stored: &[u8]) -> Result<Vec<u8>, Error>;

    fn finish(&mut self) -> Result<Vec<u8>, Error>;
}

struct PlainEncoder {
    plaintext_size: u64,
    produced: u64,
}

impl ObjectEncoder for PlainEncoder {
    fn push(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, Error> {
        self.produced = self
            .produced
            .checked_add(u64::try_from(plaintext.len()).map_err(|_| Error::InvalidLayout)?)
            .ok_or(Error::InvalidLayout)?;
        if self.produced > self.plaintext_size {
            return Err(Error::InvalidLayout);
        }
        Ok(plaintext.to_vec())
    }

    fn finish(&mut self) -> Result<Vec<u8>, Error> {
        if self.produced != self.plaintext_size {
            return Err(Error::InvalidLayout);
        }
        Ok(Vec::new())
    }
}

struct EncryptedEncoder {
    inner: unifs_crypto::ContainerEncoder,
    plaintext_size: u64,
    produced: u64,
}

impl ObjectEncoder for EncryptedEncoder {
    fn push(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, Error> {
        self.produced = self
            .produced
            .checked_add(u64::try_from(plaintext.len()).map_err(|_| Error::InvalidLayout)?)
            .ok_or(Error::InvalidLayout)?;
        if self.produced > self.plaintext_size {
            return Err(Error::InvalidLayout);
        }
        Ok(self.inner.push(plaintext)?)
    }

    fn finish(&mut self) -> Result<Vec<u8>, Error> {
        if self.produced != self.plaintext_size {
            return Err(Error::InvalidLayout);
        }
        Ok(self.inner.finish()?)
    }
}

struct PlainDecoder {
    plaintext_size: u64,
    produced: u64,
}

impl ObjectDecoder for PlainDecoder {
    fn push(&mut self, stored: &[u8]) -> Result<Vec<u8>, Error> {
        self.produced = self
            .produced
            .checked_add(u64::try_from(stored.len()).map_err(|_| Error::InvalidLayout)?)
            .ok_or(Error::InvalidLayout)?;
        if self.produced > self.plaintext_size {
            return Err(Error::StoredSizeMismatch {
                expected: self.plaintext_size,
                actual: self.produced,
            });
        }
        Ok(stored.to_vec())
    }

    fn finish(&mut self) -> Result<Vec<u8>, Error> {
        if self.produced != self.plaintext_size {
            return Err(Error::StoredSizeMismatch {
                expected: self.plaintext_size,
                actual: self.produced,
            });
        }
        Ok(Vec::new())
    }
}

struct EncryptedDecoder {
    inner: unifs_crypto::ContainerDecoder,
    file_id: FileId,
    plaintext_size: u64,
    produced: u64,
    binding_verified: bool,
}

impl EncryptedDecoder {
    fn verify_binding(&mut self) -> Result<(), Error> {
        if self.binding_verified {
            return Ok(());
        }
        let Some(header) = self.inner.header() else {
            return Ok(());
        };
        header.verify_binding(ContainerContentType::File, binding_for(&self.file_id), 0)?;
        self.binding_verified = true;
        Ok(())
    }

    fn count(&mut self, plaintext: &[u8]) -> Result<(), Error> {
        self.produced = self
            .produced
            .checked_add(u64::try_from(plaintext.len()).map_err(|_| Error::InvalidLayout)?)
            .ok_or(Error::InvalidLayout)?;
        Ok(())
    }
}

impl ObjectDecoder for EncryptedDecoder {
    fn push(&mut self, stored: &[u8]) -> Result<Vec<u8>, Error> {
        let plaintext = self.inner.push(stored)?;
        self.verify_binding()?;
        self.count(&plaintext)?;
        Ok(plaintext)
    }

    fn finish(&mut self) -> Result<Vec<u8>, Error> {
        let plaintext = self.inner.finish()?;
        self.verify_binding()?;
        self.count(&plaintext)?;
        if self.produced != self.plaintext_size {
            return Err(Error::StoredSizeMismatch {
                expected: self.plaintext_size,
                actual: self.produced,
            });
        }
        Ok(plaintext)
    }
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

fn encrypted_header(profile: &ObjectProfile, rng: &mut dyn Rng) -> Result<ContainerHeader, Error> {
    let mut adapter = RngRef(rng);
    Ok(ContainerHeader::new(
        ContainerContentType::File,
        profile.key_version,
        profile.segment_size,
        binding_for(&profile.file_id),
        0,
        &mut adapter,
    )?)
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
                let header = encrypted_header(request.profile, rng)?;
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
        range: StoredRange<'_>,
    ) -> Result<Vec<u8>, Error> {
        let StoredRange { header_prefix, stored_start, stored, start, length } = range;
        let end = start.checked_add(length).ok_or(Error::InvalidLayout)?;
        if end > profile.plaintext_size {
            return Err(Error::InvalidLayout);
        }
        match profile.encryption_mode {
            EncryptionMode::Plain => {
                if u64::try_from(stored.len()).unwrap_or(u64::MAX) != length {
                    return Err(Error::DownloadShort {
                        expected: length,
                        actual: u64::try_from(stored.len()).unwrap_or(u64::MAX),
                    });
                }
                Ok(stored.to_vec())
            }
            EncryptionMode::Encrypted => {
                let key = require_key(key)?;
                let header = ContainerHeader::decode(header_prefix)?;
                header.verify_binding(
                    ContainerContentType::File,
                    binding_for(&profile.file_id),
                    0,
                )?;
                Ok(read_plaintext_range_stored(
                    key,
                    &header,
                    profile.plaintext_size,
                    stored_start,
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

    fn encoder(
        &self,
        profile: &ObjectProfile,
        key: Option<&SecretKey>,
        rng: &mut dyn Rng,
    ) -> Result<Box<dyn ObjectEncoder>, Error> {
        match profile.encryption_mode {
            EncryptionMode::Plain => {
                Ok(Box::new(PlainEncoder { plaintext_size: profile.plaintext_size, produced: 0 }))
            }
            EncryptionMode::Encrypted => {
                let key = require_key(key)?;
                let header = encrypted_header(profile, rng)?;
                Ok(Box::new(EncryptedEncoder {
                    inner: unifs_crypto::ContainerEncoder::new(key.duplicate(), header),
                    plaintext_size: profile.plaintext_size,
                    produced: 0,
                }))
            }
        }
    }

    fn decoder(
        &self,
        profile: &ObjectProfile,
        key: Option<&SecretKey>,
    ) -> Result<Box<dyn ObjectDecoder>, Error> {
        match profile.encryption_mode {
            EncryptionMode::Plain => {
                Ok(Box::new(PlainDecoder { plaintext_size: profile.plaintext_size, produced: 0 }))
            }
            EncryptionMode::Encrypted => {
                let key = require_key(key)?;
                Ok(Box::new(EncryptedDecoder {
                    inner: unifs_crypto::ContainerDecoder::new(key.duplicate()),
                    file_id: profile.file_id,
                    plaintext_size: profile.plaintext_size,
                    produced: 0,
                    binding_verified: false,
                }))
            }
        }
    }
}
