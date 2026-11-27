use unifs_provider_api::{
    validate_capabilities, validate_display_identifier, ProviderChecksumAlg, ProviderFactory,
    ProviderId,
};

use super::Ctx;
use crate::report::{CaseRow, Token};

pub(super) fn case_identify(factory: &dyn ProviderFactory) -> CaseRow {
    if factory.identify() == ProviderId::Gdrive {
        CaseRow::passed("identify")
    } else {
        CaseRow::failed("identify", "code", Token::Code("gdrive"), Token::Differ)
    }
}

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
