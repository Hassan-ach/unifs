use unifs_types::AppHash;

pub struct StoredBytesHasher {
    inner: blake3::Hasher,
}

impl StoredBytesHasher {
    #[must_use]
    pub fn new() -> Self {
        Self { inner: blake3::Hasher::new() }
    }

    pub fn update(&mut self, bytes: &[u8]) {
        self.inner.update(bytes);
    }

    #[must_use]
    pub fn finalize(self) -> AppHash {
        app_hash(self.inner.finalize())
    }
}

impl Default for StoredBytesHasher {
    fn default() -> Self {
        Self::new()
    }
}

#[must_use]
pub fn hash_stored_bytes(bytes: &[u8]) -> AppHash {
    app_hash(blake3::hash(bytes))
}

fn app_hash(hash: blake3::Hash) -> AppHash {
    AppHash { digest: hash.as_bytes().to_vec() }
}
