//! Cases 23–25: the pre-set cancel flag on send, read, and list (spec §6.2.5).

use unifs_provider_api::{
    validate_find_result, validate_list_page, CancelFlag, PageRequest, DOWNLOAD_CHUNK_MAX,
};

use super::support::{build_row, finished_id, octet_stream, read_full, suite_name};
use super::Ctx;
use crate::report::{CaseRow, Token};

/// Case 23 (spec §6.2.5): a flag set before the send returns `provider.cancelled`,
/// the resumed token reports confirmed offset 0, and find of `cancel` is empty.
pub(super) async fn case_cancel_send(ctx: &mut Ctx) -> CaseRow {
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
        // The comparison of the reported offset is a value check: no provider
        // call failed, so the actual is `differ`, not a provider code.
        // Rendering a successful call's wrong value as `equal`/`differ` is a
        // user decision, recorded in the spec §14 decision log.
        Ok(_) => {
            return CaseRow::failed(case, "code", Token::Equal, Token::Differ);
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
pub(super) async fn case_cancel_read(ctx: &mut Ctx) -> CaseRow {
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
    match read_full(ctx.provider.as_ref(), &id, 3).await {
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
pub(super) async fn case_cancel_list(ctx: &mut Ctx) -> CaseRow {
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
