use unifs_provider_api::{LocationKind, ProviderObjectId, StorageProvider};

use crate::report::{CaseRow, Token};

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
