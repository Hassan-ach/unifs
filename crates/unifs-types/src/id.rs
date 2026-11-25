//! Identity newtypes (specs/unifs-types.md §5.2).

use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{Error, ErrorDetail};

macro_rules! define_uuid_id {
    ($name:ident) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub struct $name(#[serde(with = "crate::serde_uuid")] Uuid);

        impl $name {
            pub fn from_uuid(uuid: Uuid) -> Self {
                Self(uuid)
            }

            pub fn as_uuid(&self) -> Uuid {
                self.0
            }

            pub fn wire_bytes(&self) -> [u8; 16] {
                *self.0.as_bytes()
            }

            pub fn parse_str(s: &str) -> Result<Self, Error> {
                if s.len() != 36 {
                    return Err(Error::parse_uuid_invalid());
                }
                let uuid = Uuid::parse_str(s).map_err(|_| Error::parse_uuid_invalid())?;
                Ok(Self(uuid))
            }
        }

        impl FromStr for $name {
            type Err = Error;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Self::parse_str(s)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.0)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }

        impl PartialOrd for $name {
            fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
                Some(self.cmp(other))
            }
        }

        impl Ord for $name {
            fn cmp(&self, other: &Self) -> Ordering {
                self.wire_bytes().cmp(&other.wire_bytes())
            }
        }
    };
}

define_uuid_id!(VaultId);
define_uuid_id!(AccountId);
define_uuid_id!(NodeId);
define_uuid_id!(DeviceId);
define_uuid_id!(RequestId);

/// File nodes use the same wire type as [`NodeId`] (spec §5.13).
pub type FileId = NodeId;

/// Pending op identifier (spec §5.9).
pub type PendingOpId = Uuid;

macro_rules! define_hex16_id {
    ($name:ident, $prefix:literal, $len_detail:ident, $hex_detail:ident) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub struct $name(#[serde(with = "serde_bytes")] [u8; 16]);

        impl $name {
            pub const BYTE_LEN: usize = 16;
            pub const HEX_LEN: usize = 32;

            pub fn from_bytes(bytes: [u8; 16]) -> Self {
                Self(bytes)
            }

            pub fn as_bytes(&self) -> &[u8; 16] {
                &self.0
            }

            pub fn parse_hex(s: &str) -> Result<Self, Error> {
                if s.len() != Self::HEX_LEN {
                    return Err(Error::parse_hex(
                        stringify!($name),
                        concat!("types.parse.", $prefix, ".invalid_length"),
                        ErrorDetail::$len_detail,
                    ));
                }
                if !s.is_ascii() || !s.chars().all(|c| c.is_ascii_hexdigit()) {
                    return Err(Error::parse_hex(
                        stringify!($name),
                        concat!("types.parse.", $prefix, ".invalid_hex"),
                        ErrorDetail::$hex_detail,
                    ));
                }
                let mut out = [0u8; 16];
                for i in 0..16 {
                    let start = i * 2;
                    let pair = s.get(start..start + 2).ok_or_else(|| {
                        Error::parse_hex(
                            stringify!($name),
                            concat!("types.parse.", $prefix, ".invalid_length"),
                            ErrorDetail::$len_detail,
                        )
                    })?;
                    let byte = u8::from_str_radix(pair, 16).map_err(|_| {
                        Error::parse_hex(
                            stringify!($name),
                            concat!("types.parse.", $prefix, ".invalid_hex"),
                            ErrorDetail::$hex_detail,
                        )
                    })?;
                    let slot = out.get_mut(i).ok_or_else(|| {
                        Error::parse_hex(
                            stringify!($name),
                            concat!("types.parse.", $prefix, ".invalid_length"),
                            ErrorDetail::$len_detail,
                        )
                    })?;
                    *slot = byte;
                }
                Ok(Self(out))
            }

            pub fn to_lower_hex(&self) -> String {
                self.0.iter().map(|b| format!("{b:02x}")).collect()
            }
        }

        impl PartialOrd for $name {
            fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
                Some(self.cmp(other))
            }
        }

        impl Ord for $name {
            fn cmp(&self, other: &Self) -> Ordering {
                self.0.cmp(&other.0)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.to_lower_hex())
            }
        }
    };
}

mod serde_bytes {
    use std::fmt;

    use serde::de::{self, SeqAccess, Visitor};
    use serde::{Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8; 16], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(bytes)
    }

    struct Fixed16;

    impl<'de> Visitor<'de> for Fixed16 {
        type Value = [u8; 16];

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("16-byte string or sequence")
        }

        fn visit_bytes<E>(self, v: &[u8]) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            v.try_into().map_err(|_| E::custom("expected 16 bytes"))
        }

        fn visit_byte_buf<E>(self, v: Vec<u8>) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            v.try_into().map_err(|_| E::custom("expected 16 bytes"))
        }

        fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
        where
            A: SeqAccess<'de>,
        {
            const FIXED: usize = 16;
            let mut bytes = Vec::with_capacity(FIXED);
            while let Some(byte) = seq.next_element()? {
                if bytes.len() >= FIXED {
                    return Err(de::Error::custom(
                        "fixed 16-byte value exceeds maximum allowed length",
                    ));
                }
                bytes.push(byte);
            }
            bytes.try_into().map_err(|_| de::Error::custom("expected 16 bytes"))
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<[u8; 16], D::Error> {
        deserializer.deserialize_any(Fixed16)
    }
}

define_hex16_id!(LookupId, "lookup_id", ParseLookupIdInvalidLength, ParseLookupIdInvalidHex);
define_hex16_id!(BindingId, "binding_id", ParseBindingIdInvalidLength, ParseBindingIdInvalidHex);

/// 128-bit part cloud name as 32 hex digits (spec §3 vocabulary).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CloudObjectName(#[serde(with = "serde_bytes")] [u8; 16]);

impl CloudObjectName {
    pub const BYTE_LEN: usize = 16;
    pub const HEX_LEN: usize = 32;

    pub fn parse_hex(s: &str) -> Result<Self, Error> {
        if s.len() != Self::HEX_LEN {
            return Err(Error::parse_hex(
                "CloudObjectName",
                "types.parse.cloud_object_name.invalid_length",
                ErrorDetail::ParseCloudObjectNameInvalidLength,
            ));
        }
        if !s.is_ascii() || !s.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(Error::parse_hex(
                "CloudObjectName",
                "types.parse.cloud_object_name.invalid_hex",
                ErrorDetail::ParseCloudObjectNameInvalidHex,
            ));
        }
        let mut out = [0u8; 16];
        for i in 0..16 {
            let start = i * 2;
            let pair = s.get(start..start + 2).ok_or_else(|| {
                Error::parse_hex(
                    "CloudObjectName",
                    "types.parse.cloud_object_name.invalid_length",
                    ErrorDetail::ParseCloudObjectNameInvalidLength,
                )
            })?;
            let byte = u8::from_str_radix(pair, 16).map_err(|_| {
                Error::parse_hex(
                    "CloudObjectName",
                    "types.parse.cloud_object_name.invalid_hex",
                    ErrorDetail::ParseCloudObjectNameInvalidHex,
                )
            })?;
            let slot = out.get_mut(i).ok_or_else(|| {
                Error::parse_hex(
                    "CloudObjectName",
                    "types.parse.cloud_object_name.invalid_length",
                    ErrorDetail::ParseCloudObjectNameInvalidLength,
                )
            })?;
            *slot = byte;
        }
        Ok(Self(out))
    }

    pub fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

impl PartialOrd for CloudObjectName {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for CloudObjectName {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.cmp(&other.0)
    }
}

impl fmt::Debug for CloudObjectName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hex: String = self.0.iter().map(|b| format!("{b:02x}")).collect();
        write!(f, "CloudObjectName({hex})")
    }
}

/// Opaque provider object id (spec §5.2 parse table).
#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProviderObjectId(String);

impl ProviderObjectId {
    pub const MAX_LEN: usize = 256;

    pub fn new(s: String) -> Result<Self, Error> {
        if s.len() > Self::MAX_LEN {
            return Err(Error::parse_hex(
                "ProviderObjectId",
                "types.parse.provider_object_id.too_long",
                ErrorDetail::ParseProviderObjectIdTooLong,
            ));
        }
        if std::str::from_utf8(s.as_bytes()).is_err() {
            return Err(Error::parse_hex(
                "ProviderObjectId",
                "types.parse.provider_object_id.invalid_utf8",
                ErrorDetail::ParseProviderObjectIdInvalidUtf8,
            ));
        }
        Ok(Self(s))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[cfg(test)]
    pub(crate) fn from_decoded_string(s: String) -> Self {
        Self(s)
    }
}

impl fmt::Debug for ProviderObjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ProviderObjectId({})", self.0)
    }
}
