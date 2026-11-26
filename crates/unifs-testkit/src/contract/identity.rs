//! Cases 1–4: identity, capabilities, account info, and restore (spec §6.2.1).

use unifs_provider_api::{
    validate_capabilities, validate_display_identifier, ProviderChecksumAlg, ProviderFactory,
    ProviderId,
};

use super::Ctx;
use crate::report::{CaseRow, Token};

/// Case 1: the factory identity is `gdrive` (spec §6.2). One factory read.
pub(super) fn case_identify(factory: &dyn ProviderFactory) -> CaseRow {
    if factory.identify() == ProviderId::Gdrive {
        CaseRow::passed("identify")
    } else {
        // The identity is a value, not a returned error: the mismatch compares
        // `gdrive` against `differ` rather than a second catalog name (spec
        // §6.2 case 1; v1's catalog has no second identifier to render).
        // Rendering a successful call's wrong value as `equal`/`differ` is a
        // user decision, recorded in the spec §14 decision log.
        CaseRow::failed("identify", "code", Token::Code("gdrive"), Token::Differ)
    }
}

/// Case 2: `validate_capabilities` accepts the value, the alignment is at least
/// 1, and the checksum algorithm is `md5`; read-only (spec §6.2.1). Later cases
/// take the piece alignment and the range-read flag from the reported value.
pub(super) async fn case_capabilities(ctx: &mut Ctx) -> CaseRow {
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
pub(super) async fn case_account_info(ctx: &mut Ctx) -> CaseRow {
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
pub(super) async fn case_restore(ctx: &mut Ctx) -> CaseRow {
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
