use std::path::Path;

use provider_api::{
    validate_credentials, validate_display_identifier, validate_object_name, validate_upload_token,
    Error, ObjectInfo, ProviderChecksumAlg, ProviderHash, ProviderObjectId, ProviderTimestamp,
    QuotaState,
};

use crate::state::{Account, FactoryState, StoredKind, StoredObject, StoredSession};

const MAGIC: &[u8] = b"UMCK";
const VERSION: u8 = 1;
const META_MAGIC: &[u8] = b"UMOL";
const META_VERSION: u8 = 2;

pub(crate) struct RestoredState {
    pub(crate) account_counter: u64,
    pub(crate) accounts: Vec<Account>,
    pub(crate) missing_blobs: usize,
    pub(crate) missing_sessions: usize,
}

pub(crate) fn encode(state: &FactoryState) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    write_u64(&mut out, state.account_counter);
    write_u32(&mut out, state.accounts.len())?;
    for account in &state.accounts {
        encode_account(&mut out, account, true, false)?;
    }
    Ok(out)
}

/// Dev-profile state: object bytes live in separate encrypted blobs, so only
/// metadata is written here.
pub(crate) fn encode_metadata(state: &FactoryState) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    out.extend_from_slice(META_MAGIC);
    out.push(META_VERSION);
    write_u64(&mut out, state.account_counter);
    write_u32(&mut out, state.accounts.len())?;
    for account in &state.accounts {
        encode_account(&mut out, account, false, true)?;
    }
    Ok(out)
}

#[cfg(test)]
fn encode_metadata_v1(state: &FactoryState) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    out.extend_from_slice(META_MAGIC);
    out.push(1);
    write_u64(&mut out, state.account_counter);
    write_u32(&mut out, state.accounts.len())?;
    for account in &state.accounts {
        encode_account(&mut out, account, false, false)?;
    }
    Ok(out)
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, path)
}

fn encode_account(
    out: &mut Vec<u8>,
    account: &Account,
    inline_bytes: bool,
    with_sessions: bool,
) -> Result<(), Error> {
    write_u64(out, account.number);
    write_str(out, account.display_identifier.as_str())?;
    write_bytes(out, &account.credentials)?;
    write_u64(out, account.alignment);
    out.push(u8::from(account.range_reads));
    encode_quota(out, &account.quota);
    write_u64(out, account.pin_sum);
    write_u64(out, account.object_counter);
    write_u32(out, account.objects.len())?;
    for stored in &account.objects {
        encode_object(out, stored, inline_bytes)?;
    }
    if with_sessions {
        write_u64(out, account.session_counter);
        write_u32(out, account.sessions.len())?;
        for session in &account.sessions {
            write_bytes(out, &session.token)?;
            write_str(out, &session.location)?;
            write_bytes(out, &session.name)?;
            write_u64(out, session.total_size);
            write_u64(out, session.confirmed);
        }
    }
    Ok(())
}

fn encode_object(
    out: &mut Vec<u8>,
    stored: &StoredObject,
    inline_bytes: bool,
) -> Result<(), Error> {
    out.push(match stored.kind {
        StoredKind::Folder => 0,
        StoredKind::File => 1,
    });
    match &stored.parent {
        Some(parent) => {
            out.push(1);
            write_str(out, parent)?;
        }
        None => out.push(0),
    }
    write_bytes(out, &stored.info.provider_object_id)?;
    write_bytes(out, &stored.info.name)?;
    write_u64(out, stored.info.size);
    encode_stamp(out, &stored.info.created_at)?;
    encode_stamp(out, &stored.info.modified_at)?;
    match &stored.info.checksum {
        Some(hash) => {
            out.push(1);
            out.push(match hash.algorithm {
                ProviderChecksumAlg::Md5 => 0,
            });
            write_bytes(out, &hash.digest)?;
        }
        None => out.push(0),
    }
    if inline_bytes {
        write_bytes(out, &stored.bytes)?;
    }
    Ok(())
}

fn encode_quota(out: &mut Vec<u8>, quota: &QuotaState) {
    match quota {
        QuotaState::Finite { total_bytes, used_bytes } => {
            out.push(0);
            write_u64(out, *total_bytes);
            write_u64(out, *used_bytes);
        }
        QuotaState::Unlimited { used_bytes } => {
            out.push(1);
            write_u64(out, *used_bytes);
        }
        QuotaState::Unknown { used_bytes } => {
            out.push(2);
            match used_bytes {
                Some(used) => {
                    out.push(1);
                    write_u64(out, *used);
                }
                None => out.push(0),
            }
        }
    }
}

fn encode_stamp(out: &mut Vec<u8>, stamp: &ProviderTimestamp) -> Result<(), Error> {
    write_str(out, &stamp.original_string)?;
    match stamp.parsed_unix_ms {
        Some(parsed) => {
            out.push(1);
            write_i64(out, parsed);
        }
        None => out.push(0),
    }
    Ok(())
}

fn write_str(out: &mut Vec<u8>, text: &str) -> Result<(), Error> {
    write_bytes(out, text.as_bytes())
}

fn write_bytes(out: &mut Vec<u8>, bytes: &[u8]) -> Result<(), Error> {
    write_u32(out, bytes.len())?;
    out.extend_from_slice(bytes);
    Ok(())
}

fn write_u32(out: &mut Vec<u8>, value: usize) -> Result<(), Error> {
    out.extend_from_slice(&len_as_u32(value)?.to_le_bytes());
    Ok(())
}

fn len_as_u32(len: usize) -> Result<u32, Error> {
    u32::try_from(len).map_err(|_| Error::internal())
}

fn write_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn write_i64(out: &mut Vec<u8>, value: i64) {
    out.extend_from_slice(&value.to_le_bytes());
}

struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.position.checked_add(len)?;
        let slice = self.bytes.get(self.position..end)?;
        self.position = end;
        Some(slice)
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.position)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1)?.first().copied()
    }

    fn u32(&mut self) -> Option<u32> {
        let slice = self.take(4)?;
        Some(u32::from_le_bytes(slice.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        let slice = self.take(8)?;
        Some(u64::from_le_bytes(slice.try_into().ok()?))
    }

    fn i64(&mut self) -> Option<i64> {
        let slice = self.take(8)?;
        Some(i64::from_le_bytes(slice.try_into().ok()?))
    }

    fn bytes(&mut self) -> Option<Vec<u8>> {
        let len = self.u32()? as usize;
        self.take(len).map(|slice| slice.to_vec())
    }

    fn string(&mut self) -> Option<String> {
        String::from_utf8(self.bytes()?).ok()
    }
}

fn bounded_count(count: u32, remaining: usize) -> Option<usize> {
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

pub(crate) fn decode_metadata(
    bytes: &[u8],
    store: &crate::object_store::ObjectStore,
) -> Option<RestoredState> {
    let mut reader = Reader::new(bytes);
    if reader.take(META_MAGIC.len())? != META_MAGIC {
        return None;
    }
    let version = reader.u8()?;
    if version == 0 || version > META_VERSION {
        return None;
    }
    let with_sessions = version == 2;
    let account_counter = reader.u64()?;
    let account_count = bounded_count(reader.u32()?, reader.remaining())?;
    let mut accounts = Vec::with_capacity(account_count);
    let mut missing_blobs = 0usize;
    let mut missing_sessions = 0usize;
    for _ in 0..account_count {
        accounts.push(decode_account(
            &mut reader,
            false,
            Some(store),
            &mut missing_blobs,
            &mut missing_sessions,
            with_sessions,
        )?);
    }
    let numbers_are_unique = accounts.iter().enumerate().all(|(index, account)| {
        accounts.iter().skip(index + 1).all(|other| other.number != account.number)
    });
    if !numbers_are_unique || accounts.iter().any(|account| account.number > account_counter) {
        return None;
    }
    if reader.remaining() != 0 {
        return None;
    }
    Some(RestoredState { account_counter, accounts, missing_blobs, missing_sessions })
}

fn decode_account(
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

fn decode_object(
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

fn decode_session(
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

fn decode_quota(reader: &mut Reader<'_>) -> Option<QuotaState> {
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

fn decode_stamp(reader: &mut Reader<'_>) -> Option<ProviderTimestamp> {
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

    use std::sync::Arc;

    use super::*;
    use crate::state::FactoryState;
    use provider_api::{validate_display_identifier, Clock, DisplayIdentifier};
    use types::Timestamp;

    struct FixedClock;

    impl Clock for FixedClock {
        fn now(&self) -> Result<Timestamp, support::Error> {
            Ok(Timestamp { unix_ms: 0 })
        }
    }

    struct FixedRng;

    impl support::Rng for FixedRng {
        fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), support::Error> {
            for (index, byte) in dest.iter_mut().enumerate() {
                *byte = (index as u8).wrapping_add(9);
            }
            Ok(())
        }
    }

    #[test]
    fn version_one_metadata_without_sessions_restores_accounts_and_objects() {
        static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let id = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("unifs-meta-v1-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = crate::object_store::ObjectStore::open(&root, Box::new(FixedRng))
            .expect("object store");
        let state = state();
        let id =
            ProviderObjectId::parse_bytes(&state.accounts[0].objects[1].info.provider_object_id)
                .expect("file id");
        store.write(&id, b"abc").expect("blob");

        let bytes = encode_metadata_v1(&state).expect("version one encoding");
        let restored = decode_metadata(&bytes, &store).expect("legacy state survives");
        assert_eq!(restored.accounts.len(), 1);
        assert_eq!(restored.accounts[0].objects.len(), 2);
        assert!(restored.accounts[0].sessions.is_empty());
        assert_eq!(restored.accounts[0].objects[1].bytes, b"abc".to_vec());

        let _ = std::fs::remove_dir_all(root);
    }

    fn display(text: &str) -> DisplayIdentifier {
        validate_display_identifier(text).expect("valid display identifier")
    }

    fn account() -> Account {
        Account {
            number: 7,
            display_identifier: display("user-7@mock.local"),
            credentials: vec![1, 0, 0, 0, 0, 0, 0, 0, 7],
            alignment: 262_144,
            range_reads: true,
            quota: QuotaState::Finite { total_bytes: 100, used_bytes: 10 },
            pin_sum: 5,
            object_counter: 2,
            session_counter: 9,
            objects: vec![
                StoredObject {
                    info: ObjectInfo {
                        provider_object_id: b"m1".to_vec(),
                        name: b"unifs".to_vec(),
                        size: 0,
                        created_at: ProviderTimestamp::from_provider_string(
                            "2026-01-02T03:04:05.000Z".to_owned(),
                        ),
                        modified_at: ProviderTimestamp::from_provider_string(
                            "2026-01-02T03:04:05.000Z".to_owned(),
                        ),
                        checksum: None,
                    },
                    parent: None,
                    kind: StoredKind::Folder,
                    bytes: Vec::new(),
                },
                StoredObject {
                    info: ObjectInfo {
                        provider_object_id: b"m2".to_vec(),
                        name: b"hello.txt".to_vec(),
                        size: 3,
                        created_at: ProviderTimestamp::from_provider_string(
                            "2026-01-02T03:04:06.000Z".to_owned(),
                        ),
                        modified_at: ProviderTimestamp::from_provider_string(
                            "2026-01-02T03:04:06.000Z".to_owned(),
                        ),
                        checksum: Some(ProviderHash {
                            algorithm: ProviderChecksumAlg::Md5,
                            digest: vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
                        }),
                    },
                    parent: Some("m1".to_owned()),
                    kind: StoredKind::File,
                    bytes: b"abc".to_vec(),
                },
            ],
            sessions: Vec::new(),
            fail_after_upload: None,
            fail_after_download: None,
            issued_page_tokens: Vec::new(),
            revoked: false,
            armed: None,
            download_opens: Vec::new(),
        }
    }

    fn state() -> FactoryState {
        FactoryState {
            clock: Arc::new(FixedClock),
            alignment: 262_144,
            range_reads: true,
            initial_quota: QuotaState::Finite { total_bytes: 100, used_bytes: 0 },
            account_counter: 7,
            accounts: vec![account()],
            authorize_arm: None,
            authorize_delay_ms: 0,
            sleeper: None,
            persist: None,
            store: None,
            persist_failure: None,
            persist_reporter: Arc::new(crate::diagnostics::QuietReporter),
        }
    }

    #[test]
    fn encode_then_decode_preserves_the_durable_state() {
        let state = state();
        let bytes = encode(&state).expect("encode");
        let restored = decode(&bytes).expect("decode");
        assert_eq!(restored.account_counter, 7);
        let restored = &restored.accounts[0];
        assert_eq!(restored.number, 7);
        assert_eq!(restored.display_identifier.as_str(), "user-7@mock.local");
        assert_eq!(restored.credentials, vec![1, 0, 0, 0, 0, 0, 0, 0, 7]);
        assert_eq!(restored.alignment, 262_144);
        assert!(restored.range_reads);
        assert_eq!(restored.quota, QuotaState::Finite { total_bytes: 100, used_bytes: 10 });
        assert_eq!(restored.pin_sum, 5);
        assert_eq!(restored.object_counter, 2);
        assert_eq!(restored.session_counter, 0);
        assert_eq!(restored.objects.len(), 2);
        assert_eq!(restored.objects[0].kind, StoredKind::Folder);
        assert_eq!(restored.objects[0].parent, None);
        assert_eq!(restored.objects[1].kind, StoredKind::File);
        assert_eq!(restored.objects[1].parent, Some("m1".to_owned()));
        assert_eq!(restored.objects[1].bytes, b"abc".to_vec());
        assert_eq!(restored.objects[1].info.created_at.original_string, "2026-01-02T03:04:06.000Z");
        assert!(restored.objects[1].info.checksum.is_some());
    }

    #[test]
    fn every_truncation_of_a_valid_buffer_decodes_to_none() {
        let bytes = encode(&state()).expect("encode");
        for cut in 0..bytes.len() {
            assert!(decode(&bytes[..cut]).is_none(), "cut at {cut} must not decode");
        }
    }

    #[test]
    fn a_wrong_magic_or_unknown_version_decodes_to_none() {
        let bytes = encode(&state()).expect("encode");
        let mut wrong_magic = bytes.clone();
        wrong_magic[0] = b'X';
        assert!(decode(&wrong_magic).is_none());

        let mut unknown_version = bytes;
        unknown_version[4] = 99;
        assert!(decode(&unknown_version).is_none());
    }

    #[test]
    fn an_invalid_name_or_credentials_decodes_to_none() {
        let mut empty_name = state();
        empty_name.accounts[0].objects[1].info.name = Vec::new();
        let bytes = encode(&empty_name).expect("encode");
        assert!(decode(&bytes).is_none());

        let mut over_long_credentials = state();
        over_long_credentials.accounts[0].credentials = vec![1; 5000];
        let bytes = encode(&over_long_credentials).expect("encode");
        assert!(decode(&bytes).is_none());
    }

    #[test]
    fn a_declared_count_is_bounded_by_the_remaining_input() {
        assert!(bounded_count(u32::MAX, 0).is_none());
        assert_eq!(bounded_count(2, 2), Some(2));
        assert!(bounded_count(3, 2).is_none());
    }

    #[test]
    fn a_byte_count_that_does_not_fit_u32_is_rejected() {
        if let Ok(len) = usize::try_from(u64::from(u32::MAX) + 1) {
            assert!(len_as_u32(len).is_err());
        }
        assert!(len_as_u32(0).is_ok());
    }

    #[test]
    fn an_account_counter_below_a_restored_number_decodes_to_none() {
        let mut invalid = state();
        invalid.account_counter = 1;
        let bytes = encode(&invalid).expect("encode");
        assert!(decode(&bytes).is_none());
    }

    #[test]
    fn duplicate_restored_account_numbers_decode_to_none() {
        let mut duplicate = state();
        let mut second = account();
        second.display_identifier = display("user-7-copy@mock.local");
        duplicate.accounts.push(second);
        let bytes = encode(&duplicate).expect("encode");
        assert!(decode(&bytes).is_none());
    }
}
