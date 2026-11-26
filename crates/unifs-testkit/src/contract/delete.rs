//! Cases 21–22: the deleted duplicate and the missing delete (spec §6.2).

use unifs_provider_api::{validate_find_result, ProviderObjectId};

use super::support::{build_row, read_full, suite_name};
use super::Ctx;
use crate::report::{CaseRow, Token};

/// Case 21 (spec §6.2): delete the first duplicate id; find of `dup` then returns
/// only the other id, stat of the deleted id is `provider.stat.not_found`, and a
/// full read of the survivor returns its byte.
pub(super) async fn case_delete_one(ctx: &mut Ctx) -> CaseRow {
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
    match read_full(ctx.provider.as_ref(), &survivor_id, 1).await {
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
pub(super) async fn case_delete_missing(ctx: &mut Ctx) -> CaseRow {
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
