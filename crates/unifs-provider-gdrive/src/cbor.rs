use serde::de::DeserializeOwned;
use serde::Serialize;
use zeroize::Zeroizing;

pub(crate) const VERSION_ONE: u8 = 1;

pub(crate) fn encode_versioned<T: Serialize + ?Sized>(value: &T) -> Option<Vec<u8>> {
    let mut payload = Zeroizing::new(Vec::new());
    ciborium::ser::into_writer(value, &mut *payload).ok()?;
    let mut bytes = Vec::with_capacity(payload.len() + 1);
    bytes.push(VERSION_ONE);
    bytes.extend_from_slice(&payload);
    Some(bytes)
}

pub(crate) fn decode_versioned<T: DeserializeOwned + Serialize>(bytes: &[u8]) -> Option<T> {
    let version = *bytes.first()?;
    if version != VERSION_ONE {
        return None;
    }
    let payload = bytes.get(1..)?;
    let value: T = ciborium::de::from_reader(payload).ok()?;
    let mut canonical = Zeroizing::new(Vec::new());
    ciborium::ser::into_writer(&value, &mut *canonical).ok()?;
    if canonical.as_slice() != payload {
        return None;
    }
    Some(value)
}
