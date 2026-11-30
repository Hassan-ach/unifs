use std::path::Path;

use provider_api::Error;

use crate::state::{Account, FactoryState};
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

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, path)
}

mod decode;
mod encode;

use decode::{bounded_count, decode_account, Reader};
use encode::{encode_account, write_u32, write_u64};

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

#[cfg(test)]
pub(super) use decode::decode;
#[cfg(test)]
pub(super) use encode::encode_metadata_v1;
#[cfg(test)]
pub(crate) use encode::len_as_u32;

#[cfg(test)]
mod tests;
