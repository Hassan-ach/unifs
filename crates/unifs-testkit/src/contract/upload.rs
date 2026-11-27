use unifs_provider_api::{validate_find_result, CancelFlag, ProviderObjectId, DOWNLOAD_CHUNK_MAX};

use super::support::{
    build_row, checksum_row, octet_stream, read_full, resume_piece, stat_after_finish, suite_name,
};
use super::Ctx;
use crate::report::{CaseRow, Token};

pub(super) async fn case_upload_empty(ctx: &mut Ctx, data_id: &ProviderObjectId) -> CaseRow {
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

pub(super) async fn case_upload_short(ctx: &mut Ctx, data_id: &ProviderObjectId) -> CaseRow {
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
    match read_full(ctx.provider.as_ref(), &id, 3).await {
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

pub(super) async fn case_upload_hidden(ctx: &mut Ctx, data_id: &ProviderObjectId) -> CaseRow {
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

pub(super) async fn case_resume_partial(ctx: &mut Ctx) -> CaseRow {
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

    if alignment.checked_add(1).is_none() || alignment > DOWNLOAD_CHUNK_MAX {
        return build_row(case, "provider.capabilities.alignment");
    }

    let first_piece = resume_piece(0, alignment);
    let last_byte = (alignment % 251) as u8;
    let mut payload = first_piece.clone();
    payload.push(last_byte);
    let total = payload.len() as u64;

    let mut session = match ctx.provider.begin_upload(&data_id, &name, total, &mime).await {
        Ok(session) => session,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };

    if let Err(error) = session.send_piece(0, &first_piece, &CancelFlag::new()).await {
        return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()));
    }
    let token = session.token().clone();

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
    match read_full(ctx.provider.as_ref(), &id, total).await {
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

pub(super) async fn case_resume_bad_offset(ctx: &mut Ctx) -> CaseRow {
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

    if alignment.checked_mul(2).is_none() || alignment > DOWNLOAD_CHUNK_MAX {
        return build_row(case, "provider.capabilities.alignment");
    }
    let total = alignment * 2;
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

    drop(session);

    match ctx.provider.find_by_name(&data_id, &name).await {
        Ok(found) => {
            if let Err(error) = validate_find_result(&found) {
                return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()));
            }

            if !found.is_empty() {
                return CaseRow::failed(case, "context", Token::Equal, Token::Differ);
            }
        }
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    }
    CaseRow::passed(case)
}

pub(super) async fn case_finish_incomplete(ctx: &mut Ctx) -> CaseRow {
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
