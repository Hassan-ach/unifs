use core::fmt;

use serde::{Deserialize, Serialize};
use types::KeyVersion;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::error::Error;
use crate::secret::{SecretBytes, SecretKey};

pub const MAX_KEY_BODY_BYTES: usize = 4096;

const MIN_VAULT_KEYS: usize = 1;
const MAX_VAULT_KEYS: usize = 2;
const FILE_KEY_COUNT: usize = 1;
const KEY_BYTES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyPurpose {
    Vault,
    File,
}

pub struct VersionedKey {
    version: KeyVersion,
    key: SecretKey,
}

impl VersionedKey {
    #[must_use]
    pub fn new(version: KeyVersion, key: SecretKey) -> Self {
        Self { version, key }
    }

    #[must_use]
    pub fn version(&self) -> KeyVersion {
        self.version
    }

    #[must_use]
    pub fn key(&self) -> &SecretKey {
        &self.key
    }
}

impl fmt::Debug for VersionedKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VersionedKey")
            .field("version", &self.version)
            .field("key", &self.key)
            .finish()
    }
}

pub struct EnvelopeKeys {
    vault_keys: Vec<VersionedKey>,
    file_keys: Vec<VersionedKey>,
}

impl EnvelopeKeys {
    pub fn new(vault_keys: Vec<VersionedKey>, file_keys: Vec<VersionedKey>) -> Result<Self, Error> {
        if !(MIN_VAULT_KEYS..=MAX_VAULT_KEYS).contains(&vault_keys.len())
            || file_keys.len() != FILE_KEY_COUNT
        {
            return Err(Error::EnvelopeShape);
        }
        if !versions_are_valid(&vault_keys) || !versions_are_valid(&file_keys) {
            return Err(Error::EnvelopeShape);
        }
        Ok(Self { vault_keys, file_keys })
    }

    #[must_use]
    pub fn vault_keys(&self) -> &[VersionedKey] {
        &self.vault_keys
    }

    #[must_use]
    pub fn file_keys(&self) -> &[VersionedKey] {
        &self.file_keys
    }

    pub fn key_for_version(
        &self,
        purpose: KeyPurpose,
        version: KeyVersion,
    ) -> Result<&SecretKey, Error> {
        let list = match purpose {
            KeyPurpose::Vault => &self.vault_keys,
            KeyPurpose::File => &self.file_keys,
        };
        list.iter()
            .find(|entry| entry.version == version)
            .map(VersionedKey::key)
            .ok_or(Error::KeyVersion)
    }
}

impl fmt::Debug for EnvelopeKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnvelopeKeys")
            .field(
                "vault_versions",
                &self.vault_keys.iter().map(VersionedKey::version).collect::<Vec<_>>(),
            )
            .field(
                "file_versions",
                &self.file_keys.iter().map(VersionedKey::version).collect::<Vec<_>>(),
            )
            .finish()
    }
}

pub fn encode_keys_blob(keys: &EnvelopeKeys) -> Result<SecretBytes, Error> {
    let bytes = encode_lists(keys)?;
    Ok(SecretBytes::from_vec(bytes))
}

pub fn decode_keys_blob(bytes: &[u8]) -> Result<EnvelopeKeys, Error> {
    decode_lists(bytes)
}

pub(crate) fn encode_lists(keys: &EnvelopeKeys) -> Result<Vec<u8>, Error> {
    let wire = KeyListsWire {
        vault_keys: keys.vault_keys.iter().map(KeyEntryWire::from).collect(),
        file_keys: keys.file_keys.iter().map(KeyEntryWire::from).collect(),
    };
    let mut bytes = Vec::with_capacity(256);
    ciborium::ser::into_writer(&wire, &mut bytes).map_err(|_| Error::Cbor)?;
    if bytes.len() > MAX_KEY_BODY_BYTES {
        return Err(Error::BodyTooLarge);
    }
    Ok(bytes)
}

pub(crate) fn decode_lists(bytes: &[u8]) -> Result<EnvelopeKeys, Error> {
    if bytes.len() > MAX_KEY_BODY_BYTES {
        return Err(Error::BodyTooLarge);
    }
    let mut cursor = bytes;
    let wire: KeyListsWire = ciborium::de::from_reader(&mut cursor).map_err(|_| Error::Cbor)?;
    if !cursor.is_empty() {
        return Err(Error::EnvelopeShape);
    }
    let vault_keys =
        wire.vault_keys.iter().map(KeyEntryWire::to_versioned).collect::<Result<Vec<_>, _>>()?;
    let file_keys =
        wire.file_keys.iter().map(KeyEntryWire::to_versioned).collect::<Result<Vec<_>, _>>()?;
    EnvelopeKeys::new(vault_keys, file_keys)
}

fn versions_are_valid(list: &[VersionedKey]) -> bool {
    let mut versions = Vec::with_capacity(list.len());
    for entry in list {
        if entry.version.0 == 0 || versions.contains(&entry.version) {
            return false;
        }
        versions.push(entry.version);
    }
    true
}

#[derive(Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(deny_unknown_fields)]
struct KeyListsWire {
    vault_keys: Vec<KeyEntryWire>,
    file_keys: Vec<KeyEntryWire>,
}

#[derive(Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(deny_unknown_fields)]
struct KeyEntryWire {
    version: u32,
    #[serde(with = "wire_bytes")]
    key: Vec<u8>,
}

impl From<&VersionedKey> for KeyEntryWire {
    fn from(entry: &VersionedKey) -> Self {
        Self { version: entry.version.0, key: entry.key.expose().to_vec() }
    }
}

impl KeyEntryWire {
    fn to_versioned(&self) -> Result<VersionedKey, Error> {
        let key: [u8; KEY_BYTES] =
            self.key.as_slice().try_into().map_err(|_| Error::EnvelopeShape)?;
        if self.version == 0 {
            return Err(Error::EnvelopeShape);
        }
        Ok(VersionedKey::new(KeyVersion(self.version), SecretKey::from_bytes(key)))
    }
}

mod wire_bytes {
    use core::fmt;

    use serde::de::{self, SeqAccess, Visitor};
    use serde::{Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(bytes)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        deserializer.deserialize_byte_buf(BytesVisitor)
    }

    struct BytesVisitor;

    impl<'de> Visitor<'de> for BytesVisitor {
        type Value = Vec<u8>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a byte string")
        }

        fn visit_bytes<E: de::Error>(self, value: &[u8]) -> Result<Self::Value, E> {
            Ok(value.to_vec())
        }

        fn visit_byte_buf<E: de::Error>(self, value: Vec<u8>) -> Result<Self::Value, E> {
            Ok(value)
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Self::Value, A::Error> {
            let mut bytes = Vec::with_capacity(sequence.size_hint().unwrap_or(0).min(64));
            while let Some(byte) = sequence.next_element::<u8>()? {
                if bytes.len() >= super::MAX_KEY_BODY_BYTES {
                    return Err(de::Error::custom("key byte string too long"));
                }
                bytes.push(byte);
            }
            Ok(bytes)
        }
    }
}

#[cfg(test)]
mod unit_tests;
