use unifs_provider_api::{
    validate_find_result, validate_list_page, CancelFlag, PageRequest, DOWNLOAD_CHUNK_MAX,
};

use super::support::{build_row, finished_id, octet_stream, read_full, suite_name};
use super::Ctx;
use crate::report::{CaseRow, Token};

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

    let resumed = match ctx.provider.resume_upload(&token).await {
        Ok(session) => session,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    match resumed.confirmed_offset().await {
        Ok(0) => {}

        Ok(_) => {
            return CaseRow::failed(case, "code", Token::Equal, Token::Differ);
        }
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    }
    drop(resumed);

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

    let page = match ctx.provider.list_page(&data_id, &request, &CancelFlag::new()).await {
        Ok(page) => page,
        Err(error) => return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code())),
    };
    if let Err(error) = validate_list_page(&request, &page.items, page.next_token.as_deref()) {
        return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()));
    }
    CaseRow::passed(case)
}
