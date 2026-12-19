use crypto::{
    container_stored_size, decrypt_container, encrypt_container, read_plaintext_range_stored,
    segments_covering, stored_range_for_segments, ContainerContentType, ContainerHeader, SecretKey,
};
use support::Rng;
use types::{BindingId, EncryptionMode, FileId};

use crate::error::Error;

use super::objects::{EncryptedDecoder, EncryptedEncoder, PlainDecoder, PlainEncoder};
use super::{
    CryptoTransform, EncodeRequest, ObjectDecoder, ObjectEncoder, ObjectProfile, StoredRange,
};

pub struct ContainerTransform;

struct RngRef<'a>(&'a mut dyn Rng);

impl Rng for RngRef<'_> {
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), support::Error> {
        self.0.fill_bytes(dest)
    }
}

pub(super) fn binding_for(file_id: &FileId) -> BindingId {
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
        header_prefix: &[u8],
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
                let header = ContainerHeader::decode(header_prefix)?;
                header.verify_binding(
                    ContainerContentType::File,
                    binding_for(&profile.file_id),
                    0,
                )?;
                let segment_size = header.segment_size();
                let Some((first, last)) =
                    segments_covering(start, length, profile.plaintext_size, segment_size)?
                else {
                    return Ok((0, 0));
                };
                Ok(stored_range_for_segments(first, last, profile.plaintext_size, segment_size)?)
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
                    inner: crypto::ContainerEncoder::new(key.duplicate(), header),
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
                    inner: crypto::ContainerDecoder::new(key.duplicate()),
                    file_id: profile.file_id,
                    plaintext_size: profile.plaintext_size,
                    produced: 0,
                    binding_verified: false,
                }))
            }
        }
    }
}
