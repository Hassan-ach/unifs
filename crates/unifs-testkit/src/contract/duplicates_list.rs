//! Cases 18–20: duplicate names, the page walk, and the missing location
//! (spec §6.2.4).

use std::collections::HashSet;

use unifs_provider_api::{validate_find_result, validate_list_page, CancelFlag, PageRequest};

use super::support::{build_row, missing_id, octet_stream, stat_after_finish, suite_name};
use super::Ctx;
use crate::report::{CaseRow, Token};

/// Case 18 (spec §6.2.4): two one-byte objects named `dup` (payloads `d` and
/// `e`) finish, and find returns exactly those two infos accepted by
/// `validate_find_result`. The two creation times may be equal.
pub(super) async fn case_find_duplicates(ctx: &mut Ctx) -> CaseRow {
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
pub(super) async fn case_list_pages(ctx: &mut Ctx) -> CaseRow {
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
    let mut seen: HashSet<Vec<u8>> = HashSet::new();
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
            if !seen.insert(item.provider_object_id.clone()) {
                return CaseRow::failed(case, "missing_id", Token::Equal, Token::Differ);
            }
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
    let all_seen = ctx.finished.iter().all(|(_, id)| seen.contains(id.as_str().as_bytes()));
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
pub(super) async fn case_list_missing_location(ctx: &mut Ctx) -> CaseRow {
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
