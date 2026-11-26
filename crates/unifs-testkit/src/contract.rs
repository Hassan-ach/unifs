//! The provider contract suite (specs/unifs-testkit.md §4.3, §6.2). It awaits
//! each provider future and never polls on a timer; cases not yet implemented
//! report `skipped_dependency` until their micro-feature lands (spec §11).

use std::sync::Arc;

use unifs_provider_api::{
    validate_capabilities, validate_display_identifier, DisplayIdentifier, LocationKind,
    ProviderChecksumAlg, ProviderFactory, ProviderId, ProviderObjectId, StorageProvider,
};

use crate::error::Error;
use crate::input::{validate_input, ContractInput};
use crate::report::{CaseRow, ContractReport, Token};

/// Cases 8 through 26 land with later micro-features (spec §11). Each reports
/// `skipped_dependency` until then, keeping the report at all 26 rows.
const NOT_YET_IMPLEMENTED: &[&str] = &[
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
    /// Case 3's display identifier, which case 4's restore must match.
    display: Option<DisplayIdentifier>,
    /// The managed folder ids from cases 5 through 7 (spec §6.2).
    data_id: Option<ProviderObjectId>,
    vault_id: Option<ProviderObjectId>,
    recovery_id: Option<ProviderObjectId>,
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
        display: None,
        data_id: None,
        vault_id: None,
        recovery_id: None,
    };

    let mut rows = Vec::new();
    rows.push(case_identify(ctx.factory.as_ref()));
    rows.push(case_capabilities(ctx.provider.as_ref()));
    rows.push(case_account_info(&mut ctx).await);
    rows.push(case_restore(&mut ctx).await);

    let (row, id) =
        case_ensure(ctx.provider.as_ref(), LocationKind::Data, "ensure_data", &[]).await;
    ctx.data_id = id;
    rows.push(row);

    let others: Vec<&ProviderObjectId> = ctx.data_id.iter().collect();
    let (row, id) =
        case_ensure(ctx.provider.as_ref(), LocationKind::Vault, "ensure_vault", &others).await;
    ctx.vault_id = id;
    rows.push(row);

    let others: Vec<&ProviderObjectId> = ctx.data_id.iter().chain(ctx.vault_id.iter()).collect();
    let (row, id) =
        case_ensure(ctx.provider.as_ref(), LocationKind::Recovery, "ensure_recovery", &others)
            .await;
    ctx.recovery_id = id;
    rows.push(row);

    rows.extend(NOT_YET_IMPLEMENTED.iter().map(|&name| CaseRow::skipped(name)));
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
/// 1, and the checksum algorithm is `md5`; read-only (spec §6.2.1).
fn case_capabilities(provider: &dyn StorageProvider) -> CaseRow {
    let caps = match provider.capabilities() {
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
    // The range-read flag is recorded by later cases and never checked here.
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
