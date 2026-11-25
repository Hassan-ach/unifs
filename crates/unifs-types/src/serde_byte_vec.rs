//! Byte vectors as CBOR byte strings (digest, thumbnails).

use std::fmt;

use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserializer, Serializer};

/// Must match `records::THUMBNAIL_MAX_BYTES` (spec §5.6).
pub const THUMBNAIL_DECODE_MAX: usize = 8192;

const DIGEST_DECODE_MAX: usize = 32;

fn decode_bounded_slice<E>(v: &[u8], max_len: usize) -> Result<Vec<u8>, E>
where
    E: de::Error,
{
    if v.len() > max_len {
        Err(E::custom("byte string exceeds maximum allowed length"))
    } else {
        Ok(v.to_vec())
    }
}

fn decode_bounded_vec<E>(bytes: Vec<u8>, max_len: usize) -> Result<Vec<u8>, E>
where
    E: de::Error,
{
    if bytes.len() > max_len {
        Err(E::custom("byte string exceeds maximum allowed length"))
    } else {
        Ok(bytes)
    }
}

struct Bytes {
    max_len: usize,
}

impl Bytes {
    fn new(max_len: usize) -> Self {
        Self { max_len }
    }
}

impl<'de> Visitor<'de> for Bytes {
    type Value = Vec<u8>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("byte string or byte sequence with bounded length")
    }

    fn visit_bytes<E>(self, v: &[u8]) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        decode_bounded_slice(v, self.max_len)
    }

    fn visit_byte_buf<E>(self, v: Vec<u8>) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        decode_bounded_vec(v, self.max_len)
    }

    fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let mut bytes = Vec::with_capacity(self.max_len.min(16));
        while let Some(byte) = seq.next_element()? {
            if bytes.len() >= self.max_len {
                return Err(de::Error::custom("byte sequence exceeds maximum allowed length"));
            }
            bytes.push(byte);
        }
        Ok(bytes)
    }
}

pub fn deserialize_with_max<'de, D>(deserializer: D, max_len: usize) -> Result<Vec<u8>, D::Error>
where
    D: Deserializer<'de>,
{
    deserializer.deserialize_any(Bytes::new(max_len))
}

pub fn serialize<S>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    serializer.serialize_bytes(bytes)
}

pub mod digest {
    use super::*;

    pub fn serialize<S>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        super::serialize(bytes, serializer)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Vec<u8>, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserialize_with_max(deserializer, DIGEST_DECODE_MAX)
    }
}

pub mod option {
    use super::*;

    pub fn serialize<S>(value: &Option<Vec<u8>>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match value {
            Some(bytes) => super::serialize(bytes.as_slice(), serializer),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<Vec<u8>>, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_option(OptionVisitor)
    }

    struct OptionVisitor;

    impl<'de> Visitor<'de> for OptionVisitor {
        type Value = Option<Vec<u8>>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("optional byte string")
        }

        fn visit_none<E>(self) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            Ok(None)
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            Ok(None)
        }

        fn visit_some<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
        where
            D: Deserializer<'de>,
        {
            deserialize_with_max(deserializer, THUMBNAIL_DECODE_MAX).map(Some)
        }
    }
}
