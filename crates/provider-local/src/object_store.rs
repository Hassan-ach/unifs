//! Dev-only at-rest storage: one encrypted UNFC container per file object.
//!
//! The key is generated on first use and kept in the dev data directory. It is
//! never the vault key and is never logged. Object writers use atomic rename so
//! a crash cannot leave a half-written container at the final path.

use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crypto::{
    decrypt_container, encrypt_container, read_plaintext_range_stored, segments_covering,
    stored_range_for_segments, ContainerContentType, ContainerHeader, SecretKey,
    CONTAINER_HEADER_LEN,
};
use provider_api::{Error, ProviderObjectId};
use support::Rng;
use types::{BindingId, KeyVersion};

use crate::persist::write_atomic;

pub(crate) const KEY_FILE_NAME: &str = "object.key";
pub(crate) const OBJECTS_DIR: &str = "objects";
pub(crate) const STAGING_DIR: &str = ".staging";

const KEY_VERSION: KeyVersion = KeyVersion(1);
const SEGMENT_SIZE: u32 = 64 * 1024;

fn binding() -> BindingId {
    BindingId::from_bytes([7; 16])
}

struct RngAdapter<'a> {
    inner: &'a mut (dyn Rng + Send),
}

impl Rng for RngAdapter<'_> {
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), support::Error> {
        self.inner.fill_bytes(dest)
    }
}

pub(crate) struct ObjectStore {
    root: PathBuf,
    key: SecretKey,
    rng: Mutex<Box<dyn Rng + Send>>,
}

impl ObjectStore {
    pub(crate) fn open(root: &Path, mut rng: Box<dyn Rng + Send>) -> Result<Self, Error> {
        std::fs::create_dir_all(root).map_err(|_| Error::internal())?;
        let key_path = root.join(KEY_FILE_NAME);
        let key = match std::fs::read(&key_path) {
            Ok(bytes) => {
                let array: [u8; 32] = bytes.try_into().map_err(|_| Error::internal())?;
                SecretKey::from_bytes(array)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let mut adapter = RngAdapter { inner: rng.as_mut() };
                let key = SecretKey::generate(&mut adapter).map_err(|_| Error::internal())?;
                write_atomic(&key_path, key.expose()).map_err(|_| Error::internal())?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt as _;
                    std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600))
                        .map_err(|_| Error::internal())?;
                }
                key
            }
            Err(_) => return Err(Error::internal()),
        };
        let objects = root.join(OBJECTS_DIR);
        std::fs::create_dir_all(objects.join(STAGING_DIR)).map_err(|_| Error::internal())?;
        Ok(Self { root: objects, key, rng: Mutex::new(rng) })
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn path(&self, id: &ProviderObjectId) -> PathBuf {
        self.root.join(format!("{}.unfc", Self::hex(id.as_str().as_bytes())))
    }

    fn staging_path(&self, token: &[u8]) -> PathBuf {
        self.root.join(STAGING_DIR).join(format!("{}.unfc", Self::hex(token)))
    }

    pub(crate) fn write(&self, id: &ProviderObjectId, plaintext: &[u8]) -> Result<(), Error> {
        self.write_to(self.path(id), plaintext)
    }

    pub(crate) fn write_staging(&self, token: &[u8], plaintext: &[u8]) -> Result<(), Error> {
        self.write_to(self.staging_path(token), plaintext)
    }

    fn write_to(&self, path: PathBuf, plaintext: &[u8]) -> Result<(), Error> {
        let header = {
            let mut rng = self.rng.lock().map_err(|_| Error::internal())?;
            let mut adapter = RngAdapter { inner: rng.as_mut() };
            ContainerHeader::new(
                ContainerContentType::File,
                KEY_VERSION,
                SEGMENT_SIZE,
                binding(),
                1,
                &mut adapter,
            )
            .map_err(|_| Error::internal())?
        };
        let stored =
            encrypt_container(&self.key, &header, plaintext).map_err(|_| Error::internal())?;
        write_atomic(&path, &stored).map_err(|_| Error::internal())
    }

    pub(crate) fn read_staging(&self, token: &[u8]) -> Result<Vec<u8>, Error> {
        let stored = std::fs::read(self.staging_path(token)).map_err(|_| Error::internal())?;
        decrypt_container(&self.key, &stored).map_err(|_| Error::internal())
    }

    pub(crate) fn promote_staging(&self, token: &[u8], id: &ProviderObjectId) -> Result<(), Error> {
        std::fs::rename(self.staging_path(token), self.path(id)).map_err(|_| Error::internal())
    }

    pub(crate) fn remove_staging(&self, token: &[u8]) -> Result<(), Error> {
        match std::fs::remove_file(self.staging_path(token)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(Error::internal()),
        }
    }

    pub(crate) fn read(&self, id: &ProviderObjectId) -> Result<Vec<u8>, Error> {
        let stored = std::fs::read(self.path(id)).map_err(|_| Error::internal())?;
        decrypt_container(&self.key, &stored).map_err(|_| Error::internal())
    }

    /// Decrypts only the segments covering the requested plaintext range.
    pub(crate) fn read_range(
        &self,
        id: &ProviderObjectId,
        plaintext_len: u64,
        start: u64,
        length: u64,
    ) -> Result<Vec<u8>, Error> {
        let mut file = std::fs::File::open(self.path(id)).map_err(|_| Error::internal())?;
        let mut header_bytes = vec![0u8; CONTAINER_HEADER_LEN];
        file.read_exact(&mut header_bytes).map_err(|_| Error::internal())?;
        let header = ContainerHeader::decode(&header_bytes).map_err(|_| Error::internal())?;
        let segment_size = header.segment_size();
        let Some((first, last)) = segments_covering(start, length, plaintext_len, segment_size)
            .map_err(|_| Error::internal())?
        else {
            return Ok(Vec::new());
        };
        let (offset, region_len) =
            stored_range_for_segments(first, last, plaintext_len, segment_size)
                .map_err(|_| Error::internal())?;
        file.seek(SeekFrom::Start(offset)).map_err(|_| Error::internal())?;
        let mut region = vec![0u8; usize::try_from(region_len).map_err(|_| Error::internal())?];
        file.read_exact(&mut region).map_err(|_| Error::internal())?;
        read_plaintext_range_stored(
            &self.key,
            &header,
            plaintext_len,
            offset,
            &region,
            start,
            length,
        )
        .map_err(|_| Error::internal())
    }

    pub(crate) fn remove(&self, id: &ProviderObjectId) -> Result<(), Error> {
        match std::fs::remove_file(self.path(id)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(Error::internal()),
        }
    }
}

#[cfg(test)]
mod tests;
