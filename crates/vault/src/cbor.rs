use ciborium::Value;
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::error::Error;

const MAX_DEPTH: usize = 64;
const MAX_ITEMS: usize = 1_000_000;
const BREAK: u8 = 0xff;

pub(crate) fn encode_canonical<T: Serialize>(value: &T) -> Result<Vec<u8>, Error> {
    let mut tree = Value::serialized(value).map_err(|_| Error::cbor())?;
    canonicalize(&mut tree)?;
    write_value(&tree)
}

pub(crate) fn decode_exact<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Error> {
    scan(bytes)?;
    ciborium::de::from_reader(bytes).map_err(|_| Error::cbor())
}

fn write_value(value: &Value) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    ciborium::ser::into_writer(value, &mut bytes).map_err(|_| Error::cbor())?;
    Ok(bytes)
}

fn canonicalize(value: &mut Value) -> Result<(), Error> {
    match value {
        Value::Array(items) => {
            for item in items.iter_mut() {
                canonicalize(item)?;
            }
        }
        Value::Map(entries) => {
            for (key, child) in entries.iter_mut() {
                canonicalize(key)?;
                canonicalize(child)?;
            }
            let previous = core::mem::take(entries);
            let mut ordered = Vec::with_capacity(previous.len());
            for (key, child) in previous {
                ordered.push((key_sort_key(&key)?, key, child));
            }
            ordered.sort_by(|left, right| left.0.cmp(&right.0));
            *entries = ordered.into_iter().map(|(_, key, child)| (key, child)).collect();
        }
        Value::Tag(_, child) => canonicalize(child)?,
        _ => {}
    }
    Ok(())
}

fn key_sort_key(key: &Value) -> Result<Vec<u8>, Error> {
    match key {
        Value::Text(text) => Ok(text.as_bytes().to_vec()),
        other => write_value(other),
    }
}

fn scan(bytes: &[u8]) -> Result<usize, Error> {
    let mut budget = MAX_ITEMS;
    let end = scan_item(bytes, 0, 0, &mut budget)?;
    if end != bytes.len() {
        return Err(Error::trailing());
    }
    Ok(end)
}

fn scan_item(
    bytes: &[u8],
    position: usize,
    depth: usize,
    budget: &mut usize,
) -> Result<usize, Error> {
    if depth > MAX_DEPTH {
        return Err(Error::cbor_depth());
    }
    if *budget == 0 {
        return Err(Error::cbor_limit());
    }
    *budget -= 1;

    let initial = byte_at(bytes, position)?;
    let major = initial >> 5;
    let additional = initial & 0x1f;
    let (argument, next) = argument(bytes, position + 1, additional)?;

    match major {
        0 | 1 => {
            argument.ok_or_else(Error::cbor_structure)?;
            Ok(next)
        }
        2 | 3 => match argument {
            Some(length) => {
                let length = to_usize(length)?;
                let (_, end) = take(bytes, next, length)?;
                Ok(end)
            }
            None => scan_indefinite_string(bytes, next, major, budget),
        },
        4 => match argument {
            Some(count) => {
                ensure_count_fits(bytes, next, count)?;
                let mut cursor = next;
                for _ in 0..count {
                    cursor = scan_item(bytes, cursor, depth + 1, budget)?;
                }
                Ok(cursor)
            }
            None => {
                let mut cursor = next;
                loop {
                    if byte_at(bytes, cursor)? == BREAK {
                        return cursor.checked_add(1).ok_or_else(Error::cbor_structure);
                    }
                    cursor = scan_item(bytes, cursor, depth + 1, budget)?;
                }
            }
        },
        5 => match argument {
            Some(count) => {
                let items = count.checked_mul(2).ok_or_else(Error::cbor_structure)?;
                ensure_count_fits(bytes, next, items)?;
                let mut cursor = next;
                for _ in 0..items {
                    cursor = scan_item(bytes, cursor, depth + 1, budget)?;
                }
                Ok(cursor)
            }
            None => {
                let mut cursor = next;
                loop {
                    if byte_at(bytes, cursor)? == BREAK {
                        return cursor.checked_add(1).ok_or_else(Error::cbor_structure);
                    }
                    cursor = scan_item(bytes, cursor, depth + 1, budget)?;
                    if byte_at(bytes, cursor)? == BREAK {
                        return Err(Error::cbor_structure());
                    }
                    cursor = scan_item(bytes, cursor, depth + 1, budget)?;
                }
            }
        },
        6 => {
            argument.ok_or_else(Error::cbor_structure)?;
            scan_item(bytes, next, depth + 1, budget)
        }
        7 => {
            if additional == 31 {
                return Err(Error::cbor_structure());
            }
            argument.ok_or_else(Error::cbor_structure)?;
            Ok(next)
        }
        _ => Err(Error::cbor_structure()),
    }
}

fn scan_indefinite_string(
    bytes: &[u8],
    mut position: usize,
    major: u8,
    budget: &mut usize,
) -> Result<usize, Error> {
    loop {
        let initial = byte_at(bytes, position)?;
        if initial == BREAK {
            return Ok(position + 1);
        }
        if initial >> 5 != major {
            return Err(Error::cbor_structure());
        }
        let additional = initial & 0x1f;
        if additional == 31 {
            return Err(Error::cbor_structure());
        }
        if *budget == 0 {
            return Err(Error::cbor_limit());
        }
        *budget -= 1;
        let (argument, next) = argument(bytes, position + 1, additional)?;
        let length = to_usize(argument.ok_or_else(Error::cbor_structure)?)?;
        let (_, end) = take(bytes, next, length)?;
        position = end;
    }
}

fn argument(bytes: &[u8], position: usize, additional: u8) -> Result<(Option<u64>, usize), Error> {
    match additional {
        0..=23 => Ok((Some(u64::from(additional)), position)),
        24 => {
            let (slice, end) = take(bytes, position, 1)?;
            let value = *slice.first().ok_or_else(Error::cbor_structure)?;
            Ok((Some(u64::from(value)), end))
        }
        25 => {
            let (slice, end) = take(bytes, position, 2)?;
            let array: [u8; 2] = slice.try_into().map_err(|_| Error::cbor_structure())?;
            Ok((Some(u64::from(u16::from_be_bytes(array))), end))
        }
        26 => {
            let (slice, end) = take(bytes, position, 4)?;
            let array: [u8; 4] = slice.try_into().map_err(|_| Error::cbor_structure())?;
            Ok((Some(u64::from(u32::from_be_bytes(array))), end))
        }
        27 => {
            let (slice, end) = take(bytes, position, 8)?;
            let array: [u8; 8] = slice.try_into().map_err(|_| Error::cbor_structure())?;
            Ok((Some(u64::from_be_bytes(array)), end))
        }
        31 => Ok((None, position)),
        _ => Err(Error::cbor_structure()),
    }
}

fn byte_at(bytes: &[u8], position: usize) -> Result<u8, Error> {
    bytes.get(position).copied().ok_or_else(Error::cbor_structure)
}

fn take(bytes: &[u8], position: usize, length: usize) -> Result<(&[u8], usize), Error> {
    let end = position.checked_add(length).ok_or_else(Error::cbor_structure)?;
    let slice = bytes.get(position..end).ok_or_else(Error::cbor_structure)?;
    Ok((slice, end))
}

fn to_usize(value: u64) -> Result<usize, Error> {
    usize::try_from(value).map_err(|_| Error::cbor_structure())
}

fn ensure_count_fits(bytes: &[u8], position: usize, count: u64) -> Result<(), Error> {
    let remaining = bytes.len().saturating_sub(position);
    if count > u64::try_from(remaining).map_err(|_| Error::cbor_structure())? {
        return Err(Error::cbor_structure());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonicalize_sorts_tagged_maps_and_non_text_keys() {
        let mut value = Value::Map(vec![
            (Value::Text("b".into()), Value::Integer(1.into())),
            (
                Value::Text("a".into()),
                Value::Tag(
                    1,
                    Box::new(Value::Map(vec![
                        (Value::Text("d".into()), Value::Integer(4.into())),
                        (Value::Text("c".into()), Value::Integer(3.into())),
                    ])),
                ),
            ),
        ]);
        canonicalize(&mut value).unwrap();
        let entries = value.as_map().unwrap();
        assert_eq!(entries.first().unwrap().0.as_text(), Some("a"));
        let inner = entries.first().unwrap().1.as_tag().unwrap().1;
        let inner_entries = inner.as_map().unwrap();
        assert_eq!(inner_entries.first().unwrap().0.as_text(), Some("c"));
        assert_eq!(inner_entries.get(1).unwrap().0.as_text(), Some("d"));
        assert!(!key_sort_key(&Value::Bytes(vec![1])).unwrap().is_empty());
    }

    #[test]
    fn a_well_formed_indefinite_text_item_is_scanned_to_its_break() {
        let consumed = scan(&[0x7f, 0x61, b'a', 0xff]).unwrap();
        assert_eq!(consumed, 4);
    }

    #[test]
    fn indefinite_string_chunk_budget_and_nesting_are_rejected() {
        let mut budget = 0;
        let error = scan_indefinite_string(&[0x61, b'a', 0xff], 0, 3, &mut budget).unwrap_err();
        assert_eq!(error.code(), "vault.integrity.cbor_limit");

        let mut budget = 10;
        let error = scan_indefinite_string(&[0x7f, 0xff], 0, 3, &mut budget).unwrap_err();
        assert_eq!(error.code(), "vault.integrity.cbor_structure");
    }
}
