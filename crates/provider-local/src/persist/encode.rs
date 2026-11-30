use provider_api::{Error, ProviderChecksumAlg, ProviderTimestamp, QuotaState};

use crate::state::{Account, StoredKind, StoredObject};

#[cfg(test)]
use super::META_MAGIC;
#[cfg(test)]
use crate::state::FactoryState;

#[cfg(test)]
pub(crate) fn encode_metadata_v1(state: &FactoryState) -> Result<Vec<u8>, Error> {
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

pub(super) fn encode_account(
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

pub(super) fn write_str(out: &mut Vec<u8>, text: &str) -> Result<(), Error> {
    write_bytes(out, text.as_bytes())
}

fn write_bytes(out: &mut Vec<u8>, bytes: &[u8]) -> Result<(), Error> {
    write_u32(out, bytes.len())?;
    out.extend_from_slice(bytes);
    Ok(())
}

pub(super) fn write_u32(out: &mut Vec<u8>, value: usize) -> Result<(), Error> {
    out.extend_from_slice(&len_as_u32(value)?.to_le_bytes());
    Ok(())
}

pub(crate) fn len_as_u32(len: usize) -> Result<u32, Error> {
    u32::try_from(len).map_err(|_| Error::internal())
}

pub(super) fn write_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub(super) fn write_i64(out: &mut Vec<u8>, value: i64) {
    out.extend_from_slice(&value.to_le_bytes());
}
