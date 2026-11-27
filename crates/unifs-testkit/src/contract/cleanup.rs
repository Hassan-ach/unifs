use unifs_provider_api::{validate_find_result, ProviderObjectId};

use super::support::suite_name;
use super::Ctx;
use crate::report::{CaseRow, Token};

pub(super) async fn case_cleanup(ctx: &mut Ctx) -> CaseRow {
    let case = "cleanup";

    let owned: Vec<ProviderObjectId> = ctx
        .finished
        .iter()
        .map(|(_, id)| id.clone())
        .filter(|id| !ctx.deleted.contains(id))
        .collect();
    for id in owned {
        if let Err(error) = ctx.provider.delete_object(&id).await {
            return CaseRow::failed(case, "cleanup", Token::Ok, Token::Code(error.code()));
        }
    }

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
