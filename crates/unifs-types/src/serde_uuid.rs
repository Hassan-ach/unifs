//! UUID as 16-byte CBOR byte string (specs/unifs-types.md §5.1).

use std::fmt;

use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserializer, Serializer};
use uuid::Uuid;

const UUID_LEN: usize = 16;

struct UuidBytes;

impl<'de> Visitor<'de> for UuidBytes {
    type Value = Uuid;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a 16-byte UUID as byte string or byte sequence")
    }

    fn visit_bytes<E>(self, v: &[u8]) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        bytes_to_uuid(v).map_err(de::Error::custom)
    }

    fn visit_byte_buf<E>(self, v: Vec<u8>) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        bytes_to_uuid(&v).map_err(de::Error::custom)
    }

    fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let mut bytes = Vec::with_capacity(UUID_LEN);
        while let Some(byte) = seq.next_element()? {
            if bytes.len() >= UUID_LEN {
                return Err(de::Error::custom("uuid byte sequence exceeds maximum allowed length"));
            }
            bytes.push(byte);
        }
        bytes_to_uuid(&bytes).map_err(de::Error::custom)
    }
}

fn bytes_to_uuid(bytes: &[u8]) -> Result<Uuid, &'static str> {
    let arr: [u8; 16] = bytes.try_into().map_err(|_| "uuid byte string must be length 16")?;
    Ok(Uuid::from_bytes(arr))
}

pub fn deserialize<'de, D>(deserializer: D) -> Result<Uuid, D::Error>
where
    D: Deserializer<'de>,
{
    deserializer.deserialize_any(UuidBytes)
}

pub fn serialize<S>(uuid: &Uuid, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    serializer.serialize_bytes(uuid.as_bytes())
}
