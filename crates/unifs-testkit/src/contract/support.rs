//! Shared build and read helpers of the contract cases (spec §5.3, §6.2).

use md5::{Digest, Md5};

use unifs_provider_api::{
    validate_object_info, CancelFlag, MimeType, ObjectInfo, ObjectName, ProviderChecksumAlg,
    ProviderHash, ProviderObjectId, StorageProvider, DOWNLOAD_CHUNK_MAX,
};

use super::Ctx;
use crate::report::{CaseRow, Token};

/// Builds `{prefix}-{suffix}` for a suite object name (spec §5.3).
pub(super) fn suite_name(prefix: &[u8], suffix: &'static str) -> Option<ObjectName> {
    let mut bytes = prefix.to_vec();
    bytes.push(b'-');
    bytes.extend_from_slice(suffix.as_bytes());
    ObjectName::from_bytes(&bytes).ok()
}

/// The MIME type of every upload (spec §5.3).
pub(super) fn octet_stream() -> Option<MimeType> {
    MimeType::from_bytes(b"application/octet-stream").ok()
}

/// The row of a name or MIME build that section 5.3's rules make impossible.
pub(super) fn build_row(case: &'static str, code: &'static str) -> CaseRow {
    CaseRow::failed(case, "code", Token::Ok, Token::Code(code))
}

/// Stats the finished object immediately and reports the creation-time and
/// modification-time strings, the name, and the size against the finish result
/// (spec §6.2). Returns the finished object's id.
pub(super) async fn stat_after_finish(
    provider: &dyn StorageProvider,
    finish_info: &ObjectInfo,
    requested_name: &ObjectName,
    payload_len: u64,
    case: &'static str,
) -> Result<ProviderObjectId, CaseRow> {
    // Object information is accepted only when validate_object_info accepts it.
    if let Err(error) = validate_object_info(finish_info) {
        return Err(CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())));
    }
    // validate_object_info has already parsed this id text, so the parse here
    // cannot fail; the row names the catalog code if it ever did.
    let id = match ProviderObjectId::parse_bytes(&finish_info.provider_object_id) {
        Ok(id) => id,
        Err(_) => {
            return Err(CaseRow::failed(
                case,
                "code",
                Token::Ok,
                Token::Code("provider.object_id.invalid"),
            ))
        }
    };
    let stat_info = match provider.stat(&id).await {
        Ok(info) => info,
        Err(error) => {
            return Err(CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())))
        }
    };
    if let Err(error) = validate_object_info(&stat_info) {
        return Err(CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())));
    }
    if stat_info.created_at != finish_info.created_at
        || stat_info.modified_at != finish_info.modified_at
    {
        return Err(CaseRow::failed(case, "time", Token::Equal, Token::Differ));
    }
    if stat_info.name != requested_name.as_bytes() {
        return Err(CaseRow::failed(case, "name", Token::Equal, Token::Differ));
    }
    if stat_info.size != payload_len {
        return Err(CaseRow::failed(case, "size", Token::Equal, Token::Differ));
    }
    Ok(id)
}

/// The provider digest equals MD5 of the bytes the suite sent (spec §6.2, §10).
pub(super) fn checksum_row(
    case: &'static str,
    checksum: Option<&ProviderHash>,
    payload: &[u8],
) -> Result<(), CaseRow> {
    let digest = Md5::digest(payload);
    let matches = checksum.is_some_and(|hash| {
        hash.algorithm == ProviderChecksumAlg::Md5 && hash.digest.as_slice() == digest.as_slice()
    });
    if matches {
        Ok(())
    } else {
        Err(CaseRow::failed(case, "checksum", Token::Equal, Token::Differ))
    }
}

/// Reads a planned object whole until a read is empty, bounded by `max_bytes`
/// (the plan is specs/unifs-provider-api.md §4.8). Every caller passes the
/// payload length the suite sent, so a provider that keeps returning bytes
/// cannot grow the buffer without bound: the read stops after one chunk past
/// the bound and the overlong bytes fail the case's comparison. The stop rule
/// is a suite decision; the spec fixes only the planned window.
pub(super) async fn read_full(
    provider: &dyn StorageProvider,
    id: &ProviderObjectId,
    max_bytes: u64,
) -> Result<Vec<u8>, unifs_provider_api::Error> {
    let mut body = provider.open_download(id, None).await?;
    let mut bytes = Vec::new();
    loop {
        let chunk = body.read_chunk(DOWNLOAD_CHUNK_MAX, &CancelFlag::new()).await?;
        if chunk.is_empty() {
            return Ok(bytes);
        }
        bytes.extend_from_slice(&chunk);
        if bytes.len() as u64 > max_bytes {
            return Ok(bytes);
        }
    }
}

/// The resume payload of section 5.3: byte at index i is the remainder of i
/// divided by 251.
pub(super) fn resume_piece(from: u64, len: u64) -> Vec<u8> {
    (from..from + len).map(|index| (index % 251) as u8).collect()
}

/// The id of an object this run finished by suite name (spec §6.2.4).
pub(super) fn finished_id(ctx: &Ctx, name: &str) -> Option<ProviderObjectId> {
    ctx.finished.iter().find(|(finished, _)| *finished == name).map(|(_, id)| id.clone())
}

/// Parses one of section 5.3's fixed missing-id texts.
pub(super) fn missing_id(text: &'static str) -> Option<ProviderObjectId> {
    ProviderObjectId::parse_bytes(text.as_bytes()).ok()
}
