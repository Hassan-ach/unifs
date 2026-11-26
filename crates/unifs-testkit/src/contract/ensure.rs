//! Cases 5–7: two ensures of one managed kind return one stable id (spec §6.2).

use unifs_provider_api::{LocationKind, ProviderObjectId, StorageProvider};

use crate::report::{CaseRow, Token};

/// Cases 5–7: two ensures of one managed kind return one id that differs from
/// the ids of the kinds checked before (spec §6.2). The call changes no remote
/// state beyond the folder the first ensure creates.
pub(super) async fn case_ensure(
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
