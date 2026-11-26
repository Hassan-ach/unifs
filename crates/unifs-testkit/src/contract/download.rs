//! Cases 14–17: full and range downloads and the missing-object codes
//! (spec §6.2, §6.2.3).

use unifs_provider_api::{ByteRange, CancelFlag};

use super::support::{build_row, finished_id, missing_id, read_full};
use super::Ctx;
use crate::report::{CaseRow, Token};

/// Case 14 (spec §6.2.3): a new full read of the short object returns `abc`.
pub(super) async fn case_download_full(ctx: &mut Ctx) -> CaseRow {
    let case = "download_full";
    let Some(id) = finished_id(ctx, "short") else {
        return CaseRow::skipped(case);
    };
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

/// Case 15 (spec §6.2.3): with range reads on, the window at start 1 reads byte
/// `b` and the past-the-end windows read empty; with range reads off, the window
/// is refused with `provider.download.range_unsupported` and a full read still
/// returns `abc`.
pub(super) async fn case_download_range(ctx: &mut Ctx) -> CaseRow {
    let case = "download_range";
    let Some(id) = finished_id(ctx, "short") else {
        return CaseRow::skipped(case);
    };
    let Some(range_reads) = ctx.range_reads else {
        return CaseRow::skipped(case);
    };

    if range_reads {
        let mut body =
            match ctx.provider.open_download(&id, Some(ByteRange { start: 1, max_len: 1 })).await {
                Ok(body) => body,
                Err(error) => {
                    return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()))
                }
            };
        match body.read_chunk(1, &CancelFlag::new()).await {
            Ok(bytes) => {
                if bytes != b"b" {
                    return CaseRow::failed(case, "bytes", Token::Equal, Token::Differ);
                }
            }
            Err(error) => {
                return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()))
            }
        }
        // Starts 3 and 4 are past the three payload bytes: each read is empty.
        for start in [3, 4] {
            let mut body = match ctx
                .provider
                .open_download(&id, Some(ByteRange { start, max_len: 1 }))
                .await
            {
                Ok(body) => body,
                Err(error) => {
                    return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()))
                }
            };
            match body.read_chunk(1, &CancelFlag::new()).await {
                Ok(bytes) => {
                    if !bytes.is_empty() {
                        return CaseRow::failed(case, "bytes", Token::Equal, Token::Differ);
                    }
                }
                Err(error) => {
                    return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()))
                }
            }
        }
    } else {
        match ctx.provider.open_download(&id, Some(ByteRange { start: 1, max_len: 1 })).await {
            Ok(_) => {
                return CaseRow::failed(
                    case,
                    "code",
                    Token::Code("provider.download.range_unsupported"),
                    Token::Ok,
                )
            }
            Err(error) => {
                if error.code() != "provider.download.range_unsupported" {
                    return CaseRow::failed(
                        case,
                        "code",
                        Token::Code("provider.download.range_unsupported"),
                        Token::Code(error.code()),
                    );
                }
            }
        }
        // A full read of the short object still returns `abc` (spec §6.2.3).
        match read_full(ctx.provider.as_ref(), &id, 3).await {
            Ok(bytes) => {
                if bytes != b"abc" {
                    return CaseRow::failed(case, "bytes", Token::Equal, Token::Differ);
                }
            }
            Err(error) => {
                return CaseRow::failed(case, "code", Token::Ok, Token::Code(error.code()))
            }
        }
    }
    CaseRow::passed(case)
}

/// Case 16 (spec §6.2): an open of the `missing-object` id returns
/// `provider.download.not_found`.
pub(super) async fn case_download_missing(ctx: &mut Ctx) -> CaseRow {
    let case = "download_missing";
    let Some(id) = missing_id("missing-object") else {
        return build_row(case, "provider.object_id.invalid");
    };
    match ctx.provider.open_download(&id, None).await {
        Ok(_) => {
            return CaseRow::failed(
                case,
                "code",
                Token::Code("provider.download.not_found"),
                Token::Ok,
            )
        }
        Err(error) => {
            if error.code() != "provider.download.not_found" {
                return CaseRow::failed(
                    case,
                    "code",
                    Token::Code("provider.download.not_found"),
                    Token::Code(error.code()),
                );
            }
        }
    }
    CaseRow::passed(case)
}

/// Case 17 (spec §6.2): a stat of the `missing-object` id returns
/// `provider.stat.not_found`.
pub(super) async fn case_stat_missing(ctx: &mut Ctx) -> CaseRow {
    let case = "stat_missing";
    let Some(id) = missing_id("missing-object") else {
        return build_row(case, "provider.object_id.invalid");
    };
    match ctx.provider.stat(&id).await {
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
    CaseRow::passed(case)
}
