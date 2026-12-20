use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::error::Error;

pub(crate) fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    ciborium::ser::into_writer(value, &mut out).map_err(|_| Error::encode())?;
    Ok(out)
}

pub(crate) fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Error> {
    ciborium::de::from_reader(bytes).map_err(|_| Error::decode())
}

pub(crate) fn roundtrip<T: Serialize + DeserializeOwned>(value: &T) -> Result<T, Error> {
    decode(&encode(value)?)
}

pub(crate) fn u64_to_i64(value: u64) -> Result<i64, Error> {
    i64::try_from(value).map_err(|_| Error::value_range())
}

pub(crate) fn i64_to_u64(value: i64) -> Result<u64, Error> {
    u64::try_from(value).map_err(|_| Error::value_range())
}

pub(crate) fn u32_to_i64(value: u32) -> i64 {
    i64::from(value)
}

pub(crate) fn i64_to_u32(value: i64) -> Result<u32, Error> {
    u32::try_from(value).map_err(|_| Error::decode())
}
