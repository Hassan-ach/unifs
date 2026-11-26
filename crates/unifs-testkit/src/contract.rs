//! The provider contract suite (specs/unifs-testkit.md §4.3, §6.2). It awaits
//! each provider future and never polls on a timer; cases not yet implemented
//! report `skipped_dependency` until their micro-feature lands (spec §11).

use std::sync::Arc;

use md5::{Digest, Md5};
use unifs_provider_api::{
    validate_capabilities, validate_display_identifier, validate_find_result, validate_list_page,
    validate_object_info, ByteRange, CancelFlag, DisplayIdentifier, LocationKind, MimeType,
    ObjectInfo, ObjectName, PageRequest, ProviderChecksumAlg, ProviderFactory, ProviderHash,
    ProviderId, ProviderObjectId, StorageProvider, DOWNLOAD_CHUNK_MAX,
};

use crate::error::Error;
use crate::input::{validate_input, ContractInput};
use crate::report::{CaseRow, ContractReport, Outcome, Token};

/// Case names in section 6.2 order, fixed for v1 (spec §5.4). Index 0 is
/// unused: case numbers start at 1 and index the table directly.
const CASE_NAMES: [&str; 27] = [
    "",
    "identify",
    "capabilities",
    "account_info",
    "restore",
    "ensure_data",
    "ensure_vault",
    "ensure_recovery",
    "upload_empty",
    "upload_short",
    "upload_hidden",
    "resume_partial",
    "resume_bad_offset",
    "finish_incomplete",
    "download_full",
    "download_range",
    "download_missing",
    "stat_missing",
    "find_duplicates",
    "list_pages",
    "list_missing_location",
    "delete_one",
    "delete_missing",
    "cancel_send",
    "cancel_read",
    "cancel_list",
    "cleanup",
];

/// State one run carries from case to case (spec §6.2).
struct Ctx {
    factory: Arc<dyn ProviderFactory>,
    provider: Box<dyn StorageProvider>,
    credentials: Vec<u8>,
    /// The validated name prefix (spec §5.3).
    prefix: Vec<u8>,
    /// Case 3's display identifier, which case 4's restore must match.
    display: Option<DisplayIdentifier>,
    /// The managed folder ids from cases 5 through 7 (spec §6.2).
    data_id: Option<ProviderObjectId>,
    vault_id: Option<ProviderObjectId>,
    recovery_id: Option<ProviderObjectId>,
    /// The objects this run finished, by suite name (spec §6.2.4, §6.2.6).
    finished: Vec<(&'static str, ProviderObjectId)>,
    /// Case 2's reported piece alignment (spec §6.2.1, used by cases 11–13).
    alignment: Option<u64>,
    /// Case 2's reported range-read flag (spec §6.2.1, used by case 15).
    range_reads: Option<bool>,
    /// The validated page cap (spec §5.3, used by case 19).
    page_cap: u64,
    /// The payload byte of each finished `dup` object (spec §6.2.4, case 21).
    dup_payloads: Vec<(ProviderObjectId, u8)>,
    /// The ids case 21 deleted; case 22 and cleanup skip them (spec §6.2).
    deleted: Vec<ProviderObjectId>,
    /// Case 4's restored provider (spec §6.2, used by cases 11–13).
    restored: Option<Box<dyn StorageProvider>>,
}

/// Runs the 26 contract cases in order (spec §4.3, §6.2). The prefix and the
/// page cap are checked first; a rejected input returns `testkit.input.invalid`
/// and makes no provider call. Cleanup deletes only finished file ids this run
/// created; it never deletes location folders, never revokes, never authorizes.
pub async fn run_provider_contract(input: ContractInput) -> Result<ContractReport, Error> {
    validate_input(&input)?;
    let mut ctx = Ctx {
        factory: Arc::clone(&input.factory),
        provider: input.provider,
        credentials: input.credentials,
        prefix: input.prefix,
        display: None,
        data_id: None,
        vault_id: None,
        recovery_id: None,
        finished: Vec::new(),
        alignment: None,
        range_reads: None,
        page_cap: input.page_cap,
        dup_payloads: Vec::new(),
        deleted: Vec::new(),
        restored: None,
    };
    let mut rows: Vec<CaseRow> = Vec::new();

    // Runs one case when its required earlier cases passed; otherwise the row is
    // `skipped_dependency` and no provider call happens (spec §6.2). A required
    // case passed when its own row, already pushed, is a passed row.
    macro_rules! step {
        ($n:literal, $deps:expr, $body:expr) => {{
            let deps: &[usize] = &$deps;
            let run = deps.iter().all(|&d| {
                rows.iter().any(|row| {
                    Some(row.case) == CASE_NAMES.get(d).copied() && row.outcome == Outcome::Passed
                })
            });
            let row = if run { $body } else { CaseRow::skipped(CASE_NAMES[$n]) };
            rows.push(row);
        }};
    }

    step!(1, [], case_identify(ctx.factory.as_ref()));
    step!(2, [], case_capabilities(&mut ctx).await);
    step!(3, [], case_account_info(&mut ctx).await);
    step!(4, [], case_restore(&mut ctx).await);
    step!(5, [], {
        let (row, id) =
            case_ensure(ctx.provider.as_ref(), LocationKind::Data, "ensure_data", &[]).await;
        ctx.data_id = id;
        row
    });
    step!(6, [], {
        let others: Vec<&ProviderObjectId> = ctx.data_id.iter().collect();
        let (row, id) =
            case_ensure(ctx.provider.as_ref(), LocationKind::Vault, "ensure_vault", &others).await;
        ctx.vault_id = id;
        row
    });
    step!(7, [], {
        let others: Vec<&ProviderObjectId> =
            ctx.data_id.iter().chain(ctx.vault_id.iter()).collect();
        let (row, id) =
            case_ensure(ctx.provider.as_ref(), LocationKind::Recovery, "ensure_recovery", &others)
                .await;
        ctx.recovery_id = id;
        row
    });
    step!(8, [5], {
        match ctx.data_id.clone() {
            Some(data_id) => case_upload_empty(&mut ctx, &data_id).await,
            None => CaseRow::skipped("upload_empty"),
        }
    });
    step!(9, [5], {
        match ctx.data_id.clone() {
            Some(data_id) => case_upload_short(&mut ctx, &data_id).await,
            None => CaseRow::skipped("upload_short"),
        }
    });
    step!(10, [5], {
        match ctx.data_id.clone() {
            Some(data_id) => case_upload_hidden(&mut ctx, &data_id).await,
            None => CaseRow::skipped("upload_hidden"),
        }
    });
    step!(11, [5, 4, 2], case_resume_partial(&mut ctx).await);
    step!(12, [5, 2], case_resume_bad_offset(&mut ctx).await);
    step!(13, [5], case_finish_incomplete(&mut ctx).await);
    step!(14, [9], case_download_full(&mut ctx).await);
    step!(15, [2, 9], case_download_range(&mut ctx).await);
    step!(16, [], case_download_missing(&mut ctx).await);
    step!(17, [], case_stat_missing(&mut ctx).await);
    step!(18, [5], case_find_duplicates(&mut ctx).await);
    step!(19, [5], case_list_pages(&mut ctx).await);
    step!(20, [5], case_list_missing_location(&mut ctx).await);
    step!(21, [5, 18], case_delete_one(&mut ctx).await);
    step!(22, [5, 21], case_delete_missing(&mut ctx).await);
    step!(23, [5], case_cancel_send(&mut ctx).await);
    step!(24, [5, 9], case_cancel_read(&mut ctx).await);
    step!(25, [5], case_cancel_list(&mut ctx).await);
    // Case 26 always runs (spec §6.2).
    step!(26, [], case_cleanup(&mut ctx).await);

    Ok(ContractReport { rows })
}

/// Case 1: the factory identity is `gdrive` (spec §6.2). One factory read.
fn case_identify(factory: &dyn ProviderFactory) -> CaseRow {
    if factory.identify() == ProviderId::Gdrive {
        CaseRow::passed("identify")
    } else {
        // v1's catalog has one identifier, so a mismatch has no second name to render.
        CaseRow::failed("identify", "code", Token::Code("gdrive"), Token::Code("other"))
    }
}

/// Case 2: `validate_capabilities` accepts the value, the alignment is at least
/// 1, and the checksum algorithm is `md5`; read-only (spec §6.2.1). Later cases
/// take the piece alignment and the range-read flag from the reported value.
async fn case_capabilities(ctx: &mut Ctx) -> CaseRow {
    let caps = match ctx.provider.capabilities() {
        Ok(caps) => caps,
        Err(error) => {
            return CaseRow::failed("capabilities", "code", Token::Ok, Token::Code(error.code()))
        }
    };
    if let Err(error) =
        validate_capabilities(caps.piece_alignment, caps.checksum_algorithm, caps.range_reads)
    {
        return CaseRow::failed("capabilities", "code", Token::Ok, Token::Code(error.code()));
    }
    if caps.piece_alignment == 0 || caps.checksum_algorithm != ProviderChecksumAlg::Md5 {
        return CaseRow::failed("capabilities", "capabilities", Token::Equal, Token::Differ);
    }
    ctx.alignment = Some(caps.piece_alignment);
    ctx.range_reads = Some(caps.range_reads);
    CaseRow::passed("capabilities")
}

/// Case 3: one account-info read whose display identifier passes the provider-api
/// check; read-only (spec §6.2.1). The quota is one of the three shapes in
/// provider-api §5.2: `QuotaState` is a closed enum with exactly those shapes, so
/// the shape check holds by type and no count is compared with a fixed number.
async fn case_account_info(ctx: &mut Ctx) -> CaseRow {
    let info = match ctx.provider.account_info().await {
        Ok(info) => info,
        Err(error) => {
            return CaseRow::failed("account_info", "code", Token::Ok, Token::Code(error.code()))
        }
    };
    if let Err(error) = validate_display_identifier(info.display_identifier.as_str()) {
        return CaseRow::failed("account_info", "display", Token::Ok, Token::Code(error.code()));
    }
    ctx.display = Some(info.display_identifier);
    CaseRow::passed("account_info")
}

/// Case 4: restore of the supplied credentials succeeds, and the restored
/// provider's display identifier equals case 3's and its quota passes the same
/// shape check (spec §6.2).
async fn case_restore(ctx: &mut Ctx) -> CaseRow {
    let restored = match ctx.factory.restore(&ctx.credentials) {
        Ok(restored) => restored,
        Err(error) => {
            return CaseRow::failed("restore", "code", Token::Ok, Token::Code(error.code()))
        }
    };
    let info = match restored.account_info().await {
        Ok(info) => info,
        Err(error) => {
            return CaseRow::failed("restore", "code", Token::Ok, Token::Code(error.code()))
        }
    };
    if let Err(error) = validate_display_identifier(info.display_identifier.as_str()) {
        return CaseRow::failed("restore", "display", Token::Ok, Token::Code(error.code()));
    }
    if Some(&info.display_identifier) != ctx.display.as_ref() {
        return CaseRow::failed("restore", "display", Token::Equal, Token::Differ);
    }
    ctx.restored = Some(restored);
    CaseRow::passed("restore")
}

/// Cases 5–7: two ensures of one managed kind return one id that differs from
/// the ids of the kinds checked before (spec §6.2). The call changes no remote
/// state beyond the folder the first ensure creates.
async fn case_ensure(
    provider: &dyn StorageProvider,
    kind: LocationKind,
    case: &'static str,
    distinct_from: &[&ProviderObjectId],
) -> (CaseRow, Option<ProviderObjectId>) {
    let first = match provider.ensure_location(kind).await {
        Ok(id) => id,
        Err(error) => {
            return (CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())), None)
        }
    };
    let second = match provider.ensure_location(kind).await {
        Ok(id) => id,
        Err(error) => {
            return (CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())), None)
        }
    };
    if first != second {
        return (CaseRow::failed(case, "id", Token::Equal, Token::Differ), None);
    }
    if distinct_from.contains(&&first) {
        return (CaseRow::failed(case, "id", Token::Equal, Token::Differ), None);
    }
    (CaseRow::passed(case), Some(first))
}

/// Builds `{prefix}-{suffix}` for a suite object name (spec §5.3).
fn suite_name(prefix: &[u8], suffix: &'static str) -> Option<ObjectName> {
    let mut bytes = prefix.to_vec();
    bytes.push(b'-');
    bytes.extend_from_slice(suffix.as_bytes());
    ObjectName::from_bytes(&bytes).ok()
}

/// The MIME type of every upload (spec §5.3).
fn octet_stream() -> Option<MimeType> {
    MimeType::from_bytes(b"application/octet-stream").ok()
}

/// The row of a name or MIME build that section 5.3's rules make impossible.
fn build_row(case: &'static str, code: &'static str) -> CaseRow {
    CaseRow::failed(case, "code", Token::Ok, Token::Code(code))
}

/// Stats the finished object immediately and reports the creation-time and
/// modification-time strings, the name, and the size against the finish result
/// (spec §6.2). Returns the finished object's id.
async fn stat_after_finish(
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
fn checksum_row(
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

/// Reads the whole planned window of one object until a read is empty
/// (spec §4.8). Each read carries a fresh uncancelled flag.
async fn read_full(
    provider: &dyn StorageProvider,
    id: &ProviderObjectId,
) -> Result<Vec<u8>, unifs_provider_api::Error> {
    let mut body = provider.open_download(id, None).await?;
    let mut bytes = Vec::new();
    loop {
        let chunk = body.read_chunk(DOWNLOAD_CHUNK_MAX, &CancelFlag::new()).await?;
        if chunk.is_empty() {
            return Ok(bytes);
        }
        bytes.extend_from_slice(&chunk);
    }
}

/// Case 8: the `empty` upload is invisible before finish, finishes with no send,
/// and stats and checksums against the empty payload (spec §6.2).
async fn case_upload_empty(ctx: &mut Ctx, data_id: &ProviderObjectId) -> CaseRow {
    let case = "upload_empty";
    let Some(name) = suite_name(&ctx.prefix, "empty") else {
        return build_row(case, "provider.object_name.invalid");
    };
    let Some(mime) = octet_stream() else {
        return build_row(case, "provider.mime_type.invalid");
    };

    match ctx.provider.find_by_name(data_id, &name).await {
        Ok(found) => {
            if let Err(error) = validate_find_result(&found) {
                return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()));
            }
            if !found.is_empty() {
                return CaseRow::failed(case, "hidden", Token::Equal, Token::Differ);
            }
        }
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    }

    let session = match ctx.provider.begin_upload(data_id, &name, 0, &mime).await {
        Ok(session) => session,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    let info = match session.finish().await {
        Ok(info) => info,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    let id = match stat_after_finish(ctx.provider.as_ref(), &info, &name, 0, case).await {
        Ok(id) => id,
        Err(row) => return row,
    };
    if let Err(row) = checksum_row(case, info.checksum.as_ref(), b"") {
        return row;
    }
    ctx.finished.push(("empty", id));
    CaseRow::passed(case)
}

/// Case 9: one piece of `abc` at offset 0 finishes, stats, reads back `abc`,
/// and checksums against the `abc` digest (spec §6.2).
async fn case_upload_short(ctx: &mut Ctx, data_id: &ProviderObjectId) -> CaseRow {
    let case = "upload_short";
    let Some(name) = suite_name(&ctx.prefix, "short") else {
        return build_row(case, "provider.object_name.invalid");
    };
    let Some(mime) = octet_stream() else {
        return build_row(case, "provider.mime_type.invalid");
    };

    let mut session = match ctx.provider.begin_upload(data_id, &name, 3, &mime).await {
        Ok(session) => session,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    if let Err(error) = session.send_piece(0, b"abc", &CancelFlag::new()).await {
        return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()));
    }
    let info = match session.finish().await {
        Ok(info) => info,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    let id = match stat_after_finish(ctx.provider.as_ref(), &info, &name, 3, case).await {
        Ok(id) => id,
        Err(row) => return row,
    };
    match read_full(ctx.provider.as_ref(), &id).await {
        Ok(bytes) => {
            if bytes != b"abc" {
                return CaseRow::failed(case, "bytes", Token::Equal, Token::Differ);
            }
        }
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    }
    if let Err(row) = checksum_row(case, info.checksum.as_ref(), b"abc") {
        return row;
    }
    ctx.finished.push(("short", id));
    CaseRow::passed(case)
}

/// Case 10: an unfinished upload of byte `h` stays invisible to find
/// (spec §6.2). The session is never finished, so cleanup never deletes it.
async fn case_upload_hidden(ctx: &mut Ctx, data_id: &ProviderObjectId) -> CaseRow {
    let case = "upload_hidden";
    let Some(name) = suite_name(&ctx.prefix, "hidden") else {
        return build_row(case, "provider.object_name.invalid");
    };
    let Some(mime) = octet_stream() else {
        return build_row(case, "provider.mime_type.invalid");
    };

    let mut session = match ctx.provider.begin_upload(data_id, &name, 1, &mime).await {
        Ok(session) => session,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    if let Err(error) = session.send_piece(0, b"h", &CancelFlag::new()).await {
        return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()));
    }
    drop(session);

    match ctx.provider.find_by_name(data_id, &name).await {
        Ok(found) => {
            if let Err(error) = validate_find_result(&found) {
                return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()));
            }
            if !found.is_empty() {
                return CaseRow::failed(case, "hidden", Token::Equal, Token::Differ);
            }
        }
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    }
    CaseRow::passed(case)
}

/// The resume payload of section 5.3: byte at index i is the remainder of i
/// divided by 251.
fn resume_piece(from: u64, len: u64) -> Vec<u8> {
    (from..from + len).map(|index| (index % 251) as u8).collect()
}

/// Case 11 (spec §6.2.2): the two-piece resume. The first send is at offset 0
/// with length equal to the alignment; both the original and the case-4 restored
/// provider report that confirmed offset; the last byte lands at that offset;
/// finish, stat, checksum, and a full read all match the payload.
async fn case_resume_partial(ctx: &mut Ctx) -> CaseRow {
    let case = "resume_partial";
    let (Some(data_id), Some(alignment)) = (ctx.data_id.clone(), ctx.alignment) else {
        return CaseRow::skipped(case);
    };
    let Some(name) = suite_name(&ctx.prefix, "resume") else {
        return build_row(case, "provider.object_name.invalid");
    };
    let Some(mime) = octet_stream() else {
        return build_row(case, "provider.mime_type.invalid");
    };

    // Length is the reported alignment plus 1 (spec §5.3).
    let mut payload = resume_piece(0, alignment);
    let last_byte = (alignment % 251) as u8;
    payload.push(last_byte);
    let total = payload.len() as u64;

    let mut session = match ctx.provider.begin_upload(&data_id, &name, total, &mime).await {
        Ok(session) => session,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    // The first send is at offset 0 with length equal to the alignment: a
    // non-final piece. The confirmed offset becomes the alignment.
    let first_piece = resume_piece(0, alignment);
    if let Err(error) = session.send_piece(0, &first_piece, &CancelFlag::new()).await {
        return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()));
    }
    let token = session.token().clone();

    // resume_upload of the token on the original provider returns that offset.
    let mut resumed = match ctx.provider.resume_upload(&token).await {
        Ok(session) => session,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    match resumed.confirmed_offset().await {
        Ok(offset) => {
            if offset != alignment {
                return CaseRow::failed(case, "bytes", Token::Equal, Token::Differ);
            }
        }
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    }
    // resume_upload of the same token on the provider from case 4 returns it too.
    let Some(restored) = ctx.restored.as_ref() else {
        return CaseRow::skipped(case);
    };
    let restored_session = match restored.resume_upload(&token).await {
        Ok(session) => session,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    match restored_session.confirmed_offset().await {
        Ok(offset) => {
            if offset != alignment {
                return CaseRow::failed(case, "bytes", Token::Equal, Token::Differ);
            }
        }
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    }
    drop(restored_session);

    // The second send is the last byte at that offset.
    if let Err(error) = resumed.send_piece(alignment, &[last_byte], &CancelFlag::new()).await {
        return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()));
    }
    let info = match resumed.finish().await {
        Ok(info) => info,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    let id = match stat_after_finish(ctx.provider.as_ref(), &info, &name, total, case).await {
        Ok(id) => id,
        Err(row) => return row,
    };
    match read_full(ctx.provider.as_ref(), &id).await {
        Ok(bytes) => {
            if bytes != payload {
                return CaseRow::failed(case, "bytes", Token::Equal, Token::Differ);
            }
        }
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    }
    if let Err(row) = checksum_row(case, info.checksum.as_ref(), &payload) {
        return row;
    }
    ctx.finished.push(("resume", id));
    CaseRow::passed(case)
}

/// Case 12 (spec §6.2.2): before any successful send, a legal final piece at the
/// wrong offset is rejected with `provider.upload.offset_mismatch`, confirmed
/// offset 0 and supplied offset equal to the alignment; a following
/// confirmed-offset read returns 0; the session is never finished and `badoff`
/// stays invisible to find.
async fn case_resume_bad_offset(ctx: &mut Ctx) -> CaseRow {
    let case = "resume_bad_offset";
    let (Some(data_id), Some(alignment)) = (ctx.data_id.clone(), ctx.alignment) else {
        return CaseRow::skipped(case);
    };
    let Some(name) = suite_name(&ctx.prefix, "badoff") else {
        return build_row(case, "provider.object_name.invalid");
    };
    let Some(mime) = octet_stream() else {
        return build_row(case, "provider.mime_type.invalid");
    };

    // The bad-offset upload's length is twice the alignment (spec §5.3).
    let total = alignment.saturating_mul(2);
    let mut session = match ctx.provider.begin_upload(&data_id, &name, total, &mime).await {
        Ok(session) => session,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    let piece = resume_piece(alignment, alignment);
    match session.send_piece(alignment, &piece, &CancelFlag::new()).await {
        Ok(_) => {
            return CaseRow::failed(
                case,
                "code",
                Token::Code("provider.upload.offset_mismatch"),
                Token::Ok,
            )
        }
        Err(error) => {
            if error.code() != "provider.upload.offset_mismatch" {
                return CaseRow::failed(
                    case,
                    "code",
                    Token::Code("provider.upload.offset_mismatch"),
                    Token::Code(error.code()),
                );
            }
            let context = error.context();
            if context.confirmed_offset() != Some(0) || context.supplied_offset() != Some(alignment)
            {
                return CaseRow::failed(case, "context", Token::Equal, Token::Differ);
            }
        }
    }
    match session.confirmed_offset().await {
        Ok(offset) => {
            if offset != 0 {
                return CaseRow::failed(case, "context", Token::Equal, Token::Differ);
            }
        }
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    }
    // The suite does not finish this session (spec §6.2.2).
    drop(session);

    match ctx.provider.find_by_name(&data_id, &name).await {
        Ok(found) => {
            if let Err(error) = validate_find_result(&found) {
                return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()));
            }
            // The unfinished name is invisible; a visible one is a context failure,
            // the only value token section 6.2 lists for this case.
            if !found.is_empty() {
                return CaseRow::failed(case, "context", Token::Equal, Token::Differ);
            }
        }
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    }
    CaseRow::passed(case)
}

/// Case 13 (spec §6.2): a finish before any byte returns
/// `provider.upload.incomplete` with confirmed offset 0 and total 1, the session
/// stays open, and a send of byte `f` then completes it.
async fn case_finish_incomplete(ctx: &mut Ctx) -> CaseRow {
    let case = "finish_incomplete";
    let Some(data_id) = ctx.data_id.clone() else {
        return CaseRow::skipped(case);
    };
    let Some(name) = suite_name(&ctx.prefix, "early") else {
        return build_row(case, "provider.object_name.invalid");
    };
    let Some(mime) = octet_stream() else {
        return build_row(case, "provider.mime_type.invalid");
    };

    let session = match ctx.provider.begin_upload(&data_id, &name, 1, &mime).await {
        Ok(session) => session,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    let token = session.token().clone();
    match session.finish().await {
        Ok(_) => {
            return CaseRow::failed(
                case,
                "code",
                Token::Code("provider.upload.incomplete"),
                Token::Ok,
            )
        }
        Err(error) => {
            if error.code() != "provider.upload.incomplete" {
                return CaseRow::failed(
                    case,
                    "code",
                    Token::Code("provider.upload.incomplete"),
                    Token::Code(error.code()),
                );
            }
            let context = error.context();
            if context.confirmed_offset() != Some(0) || context.total_size() != Some(1) {
                return CaseRow::failed(case, "context", Token::Equal, Token::Differ);
            }
        }
    }

    // The session stays open: the suite resumes it and sends byte `f` (spec §6.2).
    let mut session = match ctx.provider.resume_upload(&token).await {
        Ok(session) => session,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    if let Err(error) = session.send_piece(0, b"f", &CancelFlag::new()).await {
        return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()));
    }
    let info = match session.finish().await {
        Ok(info) => info,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    let id = match stat_after_finish(ctx.provider.as_ref(), &info, &name, 1, case).await {
        Ok(id) => id,
        Err(row) => return row,
    };
    ctx.finished.push(("early", id));
    CaseRow::passed(case)
}

/// The id of an object this run finished by suite name (spec §6.2.4).
fn finished_id(ctx: &Ctx, name: &str) -> Option<ProviderObjectId> {
    ctx.finished.iter().find(|(finished, _)| *finished == name).map(|(_, id)| id.clone())
}

/// Parses one of section 5.3's fixed missing-id texts.
fn missing_id(text: &'static str) -> Option<ProviderObjectId> {
    ProviderObjectId::parse_bytes(text.as_bytes()).ok()
}

/// Case 14 (spec §6.2.3): a new full read of the short object returns `abc`.
async fn case_download_full(ctx: &mut Ctx) -> CaseRow {
    let case = "download_full";
    let Some(id) = finished_id(ctx, "short") else {
        return CaseRow::skipped(case);
    };
    match read_full(ctx.provider.as_ref(), &id).await {
        Ok(bytes) => {
            if bytes != b"abc" {
                return CaseRow::failed(case, "bytes", Token::Equal, Token::Differ);
            }
        }
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    }
    CaseRow::passed(case)
}

/// Case 15 (spec §6.2.3): with range reads on, the window at start 1 reads byte
/// `b` and the past-the-end windows read empty; with range reads off, the window
/// is refused with `provider.download.range_unsupported` and a full read still
/// returns `abc`.
async fn case_download_range(ctx: &mut Ctx) -> CaseRow {
    let case = "download_range";
    let Some(id) = finished_id(ctx, "short") else {
        return CaseRow::skipped(case);
    };
    let Some(range_reads) = ctx.range_reads else {
        return CaseRow::skipped(case);
    };

    if range_reads {
        let mut body =
            match ctx.provider.open_download(&id, Some(ByteRange { start: 1, max_len: 1 })).await {
                Ok(body) => body,
                Err(error) => {
                    return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()))
                }
            };
        match body.read_chunk(1, &CancelFlag::new()).await {
            Ok(bytes) => {
                if bytes != b"b" {
                    return CaseRow::failed(case, "bytes", Token::Equal, Token::Differ);
                }
            }
            Err(error) => {
                return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()))
            }
        }
        // Starts 3 and 4 are past the three payload bytes: each read is empty.
        for start in [3, 4] {
            let mut body = match ctx
                .provider
                .open_download(&id, Some(ByteRange { start, max_len: 1 }))
                .await
            {
                Ok(body) => body,
                Err(error) => {
                    return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()))
                }
            };
            match body.read_chunk(1, &CancelFlag::new()).await {
                Ok(bytes) => {
                    if !bytes.is_empty() {
                        return CaseRow::failed(case, "bytes", Token::Equal, Token::Differ);
                    }
                }
                Err(error) => {
                    return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()))
                }
            }
        }
    } else {
        match ctx.provider.open_download(&id, Some(ByteRange { start: 1, max_len: 1 })).await {
            Ok(_) => {
                return CaseRow::failed(
                    case,
                    "code",
                    Token::Code("provider.download.range_unsupported"),
                    Token::Ok,
                )
            }
            Err(error) => {
                if error.code() != "provider.download.range_unsupported" {
                    return CaseRow::failed(
                        case,
                        "code",
                        Token::Code("provider.download.range_unsupported"),
                        Token::Code(error.code()),
                    );
                }
            }
        }
        // A full read of the short object still returns `abc` (spec §6.2.3).
        match read_full(ctx.provider.as_ref(), &id).await {
            Ok(bytes) => {
                if bytes != b"abc" {
                    return CaseRow::failed(case, "bytes", Token::Equal, Token::Differ);
                }
            }
            Err(error) => {
                return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()))
            }
        }
    }
    CaseRow::passed(case)
}

/// Case 16 (spec §6.2): an open of the `missing-object` id returns
/// `provider.download.not_found`.
async fn case_download_missing(ctx: &mut Ctx) -> CaseRow {
    let case = "download_missing";
    let Some(id) = missing_id("missing-object") else {
        return build_row(case, "provider.object_id.invalid");
    };
    match ctx.provider.open_download(&id, None).await {
        Ok(_) => {
            return CaseRow::failed(
                case,
                "code",
                Token::Code("provider.download.not_found"),
                Token::Ok,
            )
        }
        Err(error) => {
            if error.code() != "provider.download.not_found" {
                return CaseRow::failed(
                    case,
                    "code",
                    Token::Code("provider.download.not_found"),
                    Token::Code(error.code()),
                );
            }
        }
    }
    CaseRow::passed(case)
}

/// Case 17 (spec §6.2): a stat of the `missing-object` id returns
/// `provider.stat.not_found`.
async fn case_stat_missing(ctx: &mut Ctx) -> CaseRow {
    let case = "stat_missing";
    let Some(id) = missing_id("missing-object") else {
        return build_row(case, "provider.object_id.invalid");
    };
    match ctx.provider.stat(&id).await {
        Ok(_) => {
            return CaseRow::failed(case, "code", Token::Code("provider.stat.not_found"), Token::Ok)
        }
        Err(error) => {
            if error.code() != "provider.stat.not_found" {
                return CaseRow::failed(
                    case,
                    "code",
                    Token::Code("provider.stat.not_found"),
                    Token::Code(error.code()),
                );
            }
        }
    }
    CaseRow::passed(case)
}

/// Case 18 (spec §6.2.4): two one-byte objects named `dup` (payloads `d` and
/// `e`) finish, and find returns exactly those two infos accepted by
/// `validate_find_result`. The two creation times may be equal.
async fn case_find_duplicates(ctx: &mut Ctx) -> CaseRow {
    let case = "find_duplicates";
    let Some(data_id) = ctx.data_id.clone() else {
        return CaseRow::skipped(case);
    };
    let Some(name) = suite_name(&ctx.prefix, "dup") else {
        return build_row(case, "provider.object_name.invalid");
    };
    let Some(mime) = octet_stream() else {
        return build_row(case, "provider.mime_type.invalid");
    };

    for payload in [b"d", b"e"] {
        let mut session = match ctx.provider.begin_upload(&data_id, &name, 1, &mime).await {
            Ok(session) => session,
            Err(error) => {
                return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()))
            }
        };
        if let Err(error) = session.send_piece(0, payload, &CancelFlag::new()).await {
            return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()));
        }
        let info = match session.finish().await {
            Ok(info) => info,
            Err(error) => {
                return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()))
            }
        };
        let id = match stat_after_finish(ctx.provider.as_ref(), &info, &name, 1, case).await {
            Ok(id) => id,
            Err(row) => return row,
        };
        ctx.dup_payloads.push((id.clone(), payload[0]));
        ctx.finished.push(("dup", id));
    }

    let found = match ctx.provider.find_by_name(&data_id, &name).await {
        Ok(found) => found,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    if let Err(error) = validate_find_result(&found) {
        // Unsorted results are their own detail (spec §6.2).
        if error.code() == "provider.find.unsorted" {
            return CaseRow::failed(case, "order", Token::Ok, Token::Code(error.code()));
        }
        return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()));
    }
    let finished_ids: Vec<Vec<u8>> = ctx
        .finished
        .iter()
        .filter(|(finished, _)| *finished == "dup")
        .map(|(_, id)| id.as_str().as_bytes().to_vec())
        .collect();
    let found_ids: Vec<Vec<u8>> =
        found.iter().map(|info| info.provider_object_id.clone()).collect();
    if found.len() != 2
        || finished_ids.len() != 2
        || !finished_ids.iter().all(|id| found_ids.contains(id))
    {
        return CaseRow::failed(case, "count", Token::Equal, Token::Differ);
    }
    CaseRow::passed(case)
}

/// Case 19 (spec §6.2.4): a page-size-1 walk of the Data id with no starting
/// token follows next-page tokens until one is absent, stopping after the page
/// cap. Its ids are unique and contain every finished id; the unfinished names
/// stay absent from find; order is not compared.
async fn case_list_pages(ctx: &mut Ctx) -> CaseRow {
    let case = "list_pages";
    let Some(data_id) = ctx.data_id.clone() else {
        return CaseRow::skipped(case);
    };

    // The unfinished names `hidden` and `badoff` are absent from find (spec §6.2.4).
    for suffix in ["hidden", "badoff"] {
        let Some(name) = suite_name(&ctx.prefix, suffix) else {
            return build_row(case, "provider.object_name.invalid");
        };
        match ctx.provider.find_by_name(&data_id, &name).await {
            Ok(found) => {
                if let Err(error) = validate_find_result(&found) {
                    if error.code() == "provider.find.unsorted" {
                        return CaseRow::failed(
                            case,
                            "order",
                            Token::Ok,
                            Token::Code(error.code()),
                        );
                    }
                    return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()));
                }
                if !found.is_empty() {
                    return CaseRow::failed(case, "missing_id", Token::Equal, Token::Differ);
                }
            }
            Err(error) => {
                return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()))
            }
        }
    }

    let cancel = CancelFlag::new();
    let mut token: Option<String> = None;
    let mut seen: Vec<Vec<u8>> = Vec::new();
    let mut pages = 0;
    let mut capped = false;
    loop {
        let request = PageRequest { page_size: 1, page_token: token.clone() };
        let page = match ctx.provider.list_page(&data_id, &request, &cancel).await {
            Ok(page) => page,
            Err(error) => {
                return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()))
            }
        };
        if let Err(error) = validate_list_page(&request, &page.items, page.next_token.as_deref()) {
            return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()));
        }
        for item in &page.items {
            // The walk's ids are unique (spec §6.2.4).
            if seen.contains(&item.provider_object_id) {
                return CaseRow::failed(case, "missing_id", Token::Equal, Token::Differ);
            }
            seen.push(item.provider_object_id.clone());
        }
        pages += 1;
        match page.next_token.clone() {
            Some(next) => {
                token = Some(next);
                // The walk stops after the page cap even if a token remains.
                if pages >= ctx.page_cap {
                    capped = true;
                    break;
                }
            }
            None => break,
        }
    }

    // Every id the suite has finished so far is in the walk (spec §6.2.4).
    let all_seen = ctx.finished.iter().all(|(_, id)| {
        let id_bytes = id.as_str().as_bytes().to_vec();
        seen.contains(&id_bytes)
    });
    if !all_seen {
        // Stopping at the cap is a `page_cap` failure; an exhausted walk that
        // missed a finished id is a `missing_id` failure (spec §6.2.4).
        let detail = if capped { "page_cap" } else { "missing_id" };
        return CaseRow::failed(case, detail, Token::Equal, Token::Differ);
    }
    CaseRow::passed(case)
}

/// Case 20 (spec §6.2.4): a list of the `missing-location` id with page size 1
/// and no token returns `provider.location.not_found`.
async fn case_list_missing_location(ctx: &mut Ctx) -> CaseRow {
    let case = "list_missing_location";
    let Some(id) = missing_id("missing-location") else {
        return build_row(case, "provider.object_id.invalid");
    };
    let request = PageRequest { page_size: 1, page_token: None };
    match ctx.provider.list_page(&id, &request, &CancelFlag::new()).await {
        Ok(_) => {
            return CaseRow::failed(
                case,
                "code",
                Token::Code("provider.location.not_found"),
                Token::Ok,
            )
        }
        Err(error) => {
            if error.code() != "provider.location.not_found" {
                return CaseRow::failed(
                    case,
                    "code",
                    Token::Code("provider.location.not_found"),
                    Token::Code(error.code()),
                );
            }
        }
    }
    CaseRow::passed(case)
}

/// Case 21 (spec §6.2): delete the first duplicate id; find of `dup` then returns
/// only the other id, stat of the deleted id is `provider.stat.not_found`, and a
/// full read of the survivor returns its byte.
async fn case_delete_one(ctx: &mut Ctx) -> CaseRow {
    let case = "delete_one";
    let Some(data_id) = ctx.data_id.clone() else {
        return CaseRow::skipped(case);
    };
    let Some(name) = suite_name(&ctx.prefix, "dup") else {
        return build_row(case, "provider.object_name.invalid");
    };

    let found = match ctx.provider.find_by_name(&data_id, &name).await {
        Ok(found) => found,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    if let Err(error) = validate_find_result(&found) {
        if error.code() == "provider.find.unsorted" {
            return CaseRow::failed(case, "order", Token::Ok, Token::Code(error.code()));
        }
        return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()));
    }
    // The first duplicate id in find order (spec §6.2).
    let Some(first) = found.first() else {
        return CaseRow::failed(case, "count", Token::Equal, Token::Differ);
    };
    let Some(deleted_id) = ProviderObjectId::parse_bytes(&first.provider_object_id).ok() else {
        return build_row(case, "provider.object_id.invalid");
    };
    if let Err(error) = ctx.provider.delete_object(&deleted_id).await {
        return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()));
    }
    ctx.deleted.push(deleted_id.clone());

    // Find of `dup` returns only the other id (spec §6.2).
    let found = match ctx.provider.find_by_name(&data_id, &name).await {
        Ok(found) => found,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    if let Err(error) = validate_find_result(&found) {
        if error.code() == "provider.find.unsorted" {
            return CaseRow::failed(case, "order", Token::Ok, Token::Code(error.code()));
        }
        return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()));
    }
    if found.len() != 1 {
        return CaseRow::failed(case, "count", Token::Equal, Token::Differ);
    }
    // Stat of the deleted id is `provider.stat.not_found` (spec §6.2).
    match ctx.provider.stat(&deleted_id).await {
        Ok(_) => {
            return CaseRow::failed(case, "code", Token::Code("provider.stat.not_found"), Token::Ok)
        }
        Err(error) => {
            if error.code() != "provider.stat.not_found" {
                return CaseRow::failed(
                    case,
                    "code",
                    Token::Code("provider.stat.not_found"),
                    Token::Code(error.code()),
                );
            }
        }
    }
    // A full read of the survivor returns its byte (spec §6.2).
    let Some(survivor) = found.first() else {
        return CaseRow::failed(case, "count", Token::Equal, Token::Differ);
    };
    let Some(survivor_id) = ProviderObjectId::parse_bytes(&survivor.provider_object_id).ok() else {
        return build_row(case, "provider.object_id.invalid");
    };
    let expected =
        ctx.dup_payloads.iter().find(|(id, _)| id == &survivor_id).map(|(_, byte)| *byte);
    match read_full(ctx.provider.as_ref(), &survivor_id).await {
        Ok(bytes) => {
            let right = expected.is_some_and(|byte| bytes == [byte]);
            if !right {
                return CaseRow::failed(case, "bytes", Token::Equal, Token::Differ);
            }
        }
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    }
    CaseRow::passed(case)
}

/// Case 22 (spec §6.2): a delete of the id case 21 already removed returns
/// `provider.delete.not_found`.
async fn case_delete_missing(ctx: &mut Ctx) -> CaseRow {
    let case = "delete_missing";
    let Some(deleted_id) = ctx.deleted.first().cloned() else {
        return CaseRow::skipped(case);
    };
    match ctx.provider.delete_object(&deleted_id).await {
        Ok(_) => {
            return CaseRow::failed(
                case,
                "code",
                Token::Code("provider.delete.not_found"),
                Token::Ok,
            )
        }
        Err(error) => {
            if error.code() != "provider.delete.not_found" {
                return CaseRow::failed(
                    case,
                    "code",
                    Token::Code("provider.delete.not_found"),
                    Token::Code(error.code()),
                );
            }
        }
    }
    CaseRow::passed(case)
}

/// Case 23 (spec §6.2.5): a flag set before the send returns `provider.cancelled`,
/// the resumed token reports confirmed offset 0, and find of `cancel` is empty.
async fn case_cancel_send(ctx: &mut Ctx) -> CaseRow {
    let case = "cancel_send";
    let Some(data_id) = ctx.data_id.clone() else {
        return CaseRow::skipped(case);
    };
    let Some(name) = suite_name(&ctx.prefix, "cancel") else {
        return build_row(case, "provider.object_name.invalid");
    };
    let Some(mime) = octet_stream() else {
        return build_row(case, "provider.mime_type.invalid");
    };

    let mut session = match ctx.provider.begin_upload(&data_id, &name, 1, &mime).await {
        Ok(session) => session,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    let token = session.token().clone();
    // The flag is set before the call (spec §6.2.5).
    let cancel = CancelFlag::new();
    cancel.set();
    match session.send_piece(0, b"x", &cancel).await {
        Ok(_) => {
            return CaseRow::failed(case, "code", Token::Code("provider.cancelled"), Token::Ok)
        }
        Err(error) => {
            if error.code() != "provider.cancelled" {
                return CaseRow::failed(
                    case,
                    "code",
                    Token::Code("provider.cancelled"),
                    Token::Code(error.code()),
                );
            }
        }
    }
    // Resume of that token reports confirmed offset 0 (spec §6.2.5).
    let resumed = match ctx.provider.resume_upload(&token).await {
        Ok(session) => session,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    match resumed.confirmed_offset().await {
        Ok(0) => {}
        Ok(_) => {
            return CaseRow::failed(case, "code", Token::Ok, Token::Differ);
        }
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    }
    drop(resumed);

    // Find of `cancel` is empty (spec §6.2.5).
    match ctx.provider.find_by_name(&data_id, &name).await {
        Ok(found) => {
            if let Err(error) = validate_find_result(&found) {
                if error.code() == "provider.find.unsorted" {
                    return CaseRow::failed(case, "order", Token::Ok, Token::Code(error.code()));
                }
                return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()));
            }
            if !found.is_empty() {
                return CaseRow::failed(case, "hidden", Token::Equal, Token::Differ);
            }
        }
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    }
    CaseRow::passed(case)
}

/// Case 24 (spec §6.2.5): a read of a new full body of the short object with the
/// flag set returns `provider.cancelled`; a later open without the flag still
/// returns `abc`.
async fn case_cancel_read(ctx: &mut Ctx) -> CaseRow {
    let case = "cancel_read";
    let Some(id) = finished_id(ctx, "short") else {
        return CaseRow::skipped(case);
    };

    let mut body = match ctx.provider.open_download(&id, None).await {
        Ok(body) => body,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    let cancel = CancelFlag::new();
    cancel.set();
    match body.read_chunk(DOWNLOAD_CHUNK_MAX, &cancel).await {
        Ok(_) => {
            return CaseRow::failed(case, "code", Token::Code("provider.cancelled"), Token::Ok)
        }
        Err(error) => {
            if error.code() != "provider.cancelled" {
                return CaseRow::failed(
                    case,
                    "code",
                    Token::Code("provider.cancelled"),
                    Token::Code(error.code()),
                );
            }
        }
    }
    // A later open without the flag still returns `abc` (spec §6.2.5).
    match read_full(ctx.provider.as_ref(), &id).await {
        Ok(bytes) => {
            if bytes != b"abc" {
                return CaseRow::failed(case, "bytes", Token::Equal, Token::Differ);
            }
        }
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    }
    CaseRow::passed(case)
}

/// Case 25 (spec §6.2.5): a page request with the flag set returns
/// `provider.cancelled` and no page; a later list without the flag returns a page.
async fn case_cancel_list(ctx: &mut Ctx) -> CaseRow {
    let case = "cancel_list";
    let Some(data_id) = ctx.data_id.clone() else {
        return CaseRow::skipped(case);
    };

    let request = PageRequest { page_size: 1, page_token: None };
    let cancel = CancelFlag::new();
    cancel.set();
    match ctx.provider.list_page(&data_id, &request, &cancel).await {
        Ok(_) => {
            return CaseRow::failed(case, "code", Token::Code("provider.cancelled"), Token::Ok)
        }
        Err(error) => {
            if error.code() != "provider.cancelled" {
                return CaseRow::failed(
                    case,
                    "code",
                    Token::Code("provider.cancelled"),
                    Token::Code(error.code()),
                );
            }
        }
    }
    // A later list without the flag returns a page (spec §6.2.5).
    let page = match ctx.provider.list_page(&data_id, &request, &CancelFlag::new()).await {
        Ok(page) => page,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    if let Err(error) = validate_list_page(&request, &page.items, page.next_token.as_deref()) {
        return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()));
    }
    CaseRow::passed(case)
}

/// Case 26 (spec §6.2.6): cleanup deletes every finished file id this run still
/// owns — not the id already removed by delete_one, not the location ids, and not
/// the unfinished sessions. A following find of each suite name is empty.
async fn case_cleanup(ctx: &mut Ctx) -> CaseRow {
    let case = "cleanup";

    // The ids this run finished and has not already deleted (spec §6.2, §6.2.6).
    let owned: Vec<ProviderObjectId> = ctx
        .finished
        .iter()
        .map(|(_, id)| id.clone())
        .filter(|id| !ctx.deleted.contains(id))
        .collect();
    for id in owned {
        if let Err(error) = ctx.provider.delete_object(&id).await {
            // provider.delete.not_found during cleanup is a failure with detail
            // `cleanup` (spec §6.2.6).
            return CaseRow::failed(case, "cleanup", Token::Ok, Token::Code(error.code()));
        }
    }

    // A following find of each suite name returns an empty sequence (spec §6.2.6).
    for suffix in ["empty", "short", "hidden", "resume", "badoff", "early", "dup", "cancel"] {
        let Some(name) = suite_name(&ctx.prefix, suffix) else {
            return CaseRow::failed(case, "cleanup", Token::Equal, Token::Differ);
        };
        let Some(data_id) = ctx.data_id.clone() else {
            return CaseRow::failed(case, "cleanup", Token::Equal, Token::Differ);
        };
        match ctx.provider.find_by_name(&data_id, &name).await {
            Ok(found) => {
                if let Err(error) = validate_find_result(&found) {
                    if error.code() == "provider.find.unsorted" {
                        return CaseRow::failed(
                            case,
                            "cleanup",
                            Token::Ok,
                            Token::Code(error.code()),
                        );
                    }
                    return CaseRow::failed(case, "cleanup", Token::Ok, Token::Code(error.code()));
                }
                if !found.is_empty() {
                    return CaseRow::failed(case, "cleanup", Token::Equal, Token::Differ);
                }
            }
            Err(error) => {
                return CaseRow::failed(case, "cleanup", Token::Ok, Token::Code(error.code()))
            }
        }
    }
    CaseRow::passed(case)
}
