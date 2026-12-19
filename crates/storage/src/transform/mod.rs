use crypto::{SecretKey, StoredBytesHasher};
use support::Rng;
use types::{AppHash, EncryptionMode, FileId, KeyVersion};

use crate::error::Error;
mod container_transform;
mod objects;

pub use container_transform::ContainerTransform;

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
        header_prefix: &[u8],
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
