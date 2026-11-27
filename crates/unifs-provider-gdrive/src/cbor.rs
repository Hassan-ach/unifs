use zeroize::Zeroizing;

pub(crate) const VERSION_ONE: u8 = 1;

pub(crate) fn encode_versioned(text: &str) -> Option<Vec<u8>> {
    if text.is_empty() {
        return None;
    }
    let mut payload = Vec::new();
    ciborium::ser::into_writer(&text, &mut payload).ok()?;
    let mut bytes = Vec::with_capacity(payload.len() + 1);
    bytes.push(VERSION_ONE);
    bytes.extend_from_slice(&payload);
    Some(bytes)
}

pub(crate) fn decode_versioned(bytes: &[u8]) -> Option<Zeroizing<String>> {
    let version = *bytes.first()?;
    if version != VERSION_ONE {
        return None;
    }
    let payload = bytes.get(1..)?;
    let text: String = ciborium::de::from_reader(payload).ok()?;
    if text.is_empty() {
        return None;
    }
    let mut canonical = Vec::new();
    ciborium::ser::into_writer(&text, &mut canonical).ok()?;
    if canonical != payload {
        return None;
    }
    Some(Zeroizing::new(text))
}
