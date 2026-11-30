use provider_api::{
    validate_credentials, validate_display_identifier, validate_object_name, validate_upload_token,
    ObjectInfo, ProviderChecksumAlg, ProviderHash, ProviderObjectId, ProviderTimestamp, QuotaState,
};

use crate::state::{Account, StoredKind, StoredObject, StoredSession};

#[cfg(test)]
use super::{RestoredState, MAGIC, VERSION};

pub(super) struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    pub(super) fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.position.checked_add(len)?;
        let slice = self.bytes.get(self.position..end)?;
        self.position = end;
        Some(slice)
    }

    pub(super) fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.position)
    }

    pub(super) fn u8(&mut self) -> Option<u8> {
        self.take(1)?.first().copied()
    }

    pub(super) fn u32(&mut self) -> Option<u32> {
        let slice = self.take(4)?;
        Some(u32::from_le_bytes(slice.try_into().ok()?))
    }

    pub(super) fn u64(&mut self) -> Option<u64> {
        let slice = self.take(8)?;
        Some(u64::from_le_bytes(slice.try_into().ok()?))
    }

    pub(super) fn i64(&mut self) -> Option<i64> {
        let slice = self.take(8)?;
        Some(i64::from_le_bytes(slice.try_into().ok()?))
    }

    pub(super) fn bytes(&mut self) -> Option<Vec<u8>> {
        let len = self.u32()? as usize;
        self.take(len).map(|slice| slice.to_vec())
    }

    pub(super) fn string(&mut self) -> Option<String> {
        String::from_utf8(self.bytes()?).ok()
    }
}

pub(super) fn bounded_count(count: u32, remaining: usize) -> Option<usize> {
    let count = usize::try_from(count).ok()?;
    (count <= remaining).then_some(count)
}

#[cfg(test)]
pub(crate) fn decode(bytes: &[u8]) -> Option<RestoredState> {
    let mut reader = Reader::new(bytes);
    if reader.take(MAGIC.len())? != MAGIC {
        return None;
    }
    if reader.u8()? != VERSION {
        return None;
    }
    let account_counter = reader.u64()?;
    let account_count = bounded_count(reader.u32()?, reader.remaining())?;
    let mut accounts = Vec::with_capacity(account_count);
    for _ in 0..account_count {
        accounts.push(decode_account(&mut reader, true, None, &mut 0, &mut 0, false)?);
    }
    let numbers_are_unique = accounts.iter().enumerate().all(|(index, account)| {
        accounts.iter().skip(index + 1).all(|other| other.number != account.number)
    });
    if !numbers_are_unique || accounts.iter().any(|account| account.number > account_counter) {
        return None;
    }
    Some(RestoredState { account_counter, accounts, missing_blobs: 0, missing_sessions: 0 })
}

pub(super) fn decode_account(
    reader: &mut Reader<'_>,
    inline_bytes: bool,
    store: Option<&crate::object_store::ObjectStore>,
    missing_blobs: &mut usize,
    missing_sessions: &mut usize,
    with_sessions: bool,
) -> Option<Account> {
    let number = reader.u64()?;
    let display_identifier = validate_display_identifier(&reader.string()?).ok()?;
    let credentials = reader.bytes()?;
    let alignment = reader.u64()?;
    let range_reads = reader.u8()? != 0;
    let quota = decode_quota(reader)?;
    let pin_sum = reader.u64()?;
    let object_counter = reader.u64()?;
    let object_count = bounded_count(reader.u32()?, reader.remaining())?;
    let mut objects = Vec::with_capacity(object_count);
    for _ in 0..object_count {
        if inline_bytes {
            objects.push(decode_object(reader, inline_bytes, store, missing_blobs)?);
        } else if let Some(object) = decode_object(reader, inline_bytes, store, missing_blobs) {
            objects.push(object);
        }
    }
    let (sessions, session_counter) = if inline_bytes || !with_sessions {
        (Vec::new(), 0)
    } else {
        let persisted_counter = reader.u64()?;
        let count = bounded_count(reader.u32()?, reader.remaining())?;
        let mut sessions = Vec::with_capacity(count);
        for _ in 0..count {
            if let Some(session) = decode_session(reader, store, missing_sessions) {
                sessions.push(session);
            }
        }
        (sessions, persisted_counter)
    };
    validate_credentials(&credentials).ok()?;
    Some(Account {
        number,
        display_identifier,
        credentials,
        alignment,
        range_reads,
        quota,
        pin_sum,
        object_counter,
        session_counter,
        objects,
        sessions,
        fail_after_upload: None,
        fail_after_download: None,
        issued_page_tokens: Vec::new(),
        revoked: false,
        armed: None,
        download_opens: Vec::new(),
    })
}

pub(super) fn decode_object(
    reader: &mut Reader<'_>,
    inline_bytes: bool,
    store: Option<&crate::object_store::ObjectStore>,
    missing_blobs: &mut usize,
) -> Option<StoredObject> {
    let kind = match reader.u8()? {
        0 => StoredKind::Folder,
        1 => StoredKind::File,
        _ => return None,
    };
    let parent = match reader.u8()? {
        0 => None,
        1 => Some(reader.string()?),
        _ => return None,
    };
    let provider_object_id = reader.bytes()?;
    let name = reader.bytes()?;
    let size = reader.u64()?;
    let created_at = decode_stamp(reader)?;
    let modified_at = decode_stamp(reader)?;
    let checksum = match reader.u8()? {
        0 => None,
        1 => {
            let algorithm = match reader.u8()? {
                0 => ProviderChecksumAlg::Md5,
                _ => return None,
            };
            Some(ProviderHash { algorithm, digest: reader.bytes()? })
        }
        _ => return None,
    };
    let parsed_id = ProviderObjectId::parse_bytes(&provider_object_id).ok()?;
    let bytes = if inline_bytes {
        reader.bytes()?
    } else if kind == StoredKind::Folder {
        Vec::new()
    } else {
        match store.and_then(|store| store.read(&parsed_id).ok()) {
            Some(bytes) => bytes,
            None => {
                *missing_blobs += 1;
                return None;
            }
        }
    };
    validate_object_name(&name).ok()?;
    let info = ObjectInfo { provider_object_id, name, size, created_at, modified_at, checksum };
    Some(StoredObject { info, parent, kind, bytes })
}

pub(super) fn decode_session(
    reader: &mut Reader<'_>,
    store: Option<&crate::object_store::ObjectStore>,
    missing_sessions: &mut usize,
) -> Option<StoredSession> {
    let token = reader.bytes()?;
    let location = reader.string()?;
    let name = reader.bytes()?;
    let total_size = reader.u64()?;
    let confirmed = reader.u64()?;
    let buffer = match store.and_then(|store| store.read_staging(&token).ok()) {
        Some(buffer) => buffer,
        None => {
            *missing_sessions += 1;
            return None;
        }
    };
    if validate_upload_token(&token).is_err() {
        *missing_sessions += 1;
        return None;
    }
    let mut buffer = buffer;
    if let Ok(confirmed_len) = usize::try_from(confirmed) {
        buffer.truncate(confirmed_len);
    }
    Some(StoredSession { token, location, name, total_size, confirmed, buffer })
}

pub(super) fn decode_quota(reader: &mut Reader<'_>) -> Option<QuotaState> {
    match reader.u8()? {
        0 => Some(QuotaState::Finite { total_bytes: reader.u64()?, used_bytes: reader.u64()? }),
        1 => Some(QuotaState::Unlimited { used_bytes: reader.u64()? }),
        2 => {
            let used_bytes = match reader.u8()? {
                0 => None,
                1 => Some(reader.u64()?),
                _ => return None,
            };
            Some(QuotaState::Unknown { used_bytes })
        }
        _ => None,
    }
}

pub(super) fn decode_stamp(reader: &mut Reader<'_>) -> Option<ProviderTimestamp> {
    let original_string = reader.string()?;
    if original_string.len() > ProviderTimestamp::MAX_ORIGINAL_LEN {
        return None;
    }
    let parsed_unix_ms = match reader.u8()? {
        0 => None,
        1 => Some(reader.i64()?),
        _ => return None,
    };
    Some(ProviderTimestamp { original_string, parsed_unix_ms })
}
