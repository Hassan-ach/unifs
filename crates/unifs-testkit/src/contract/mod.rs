//! The provider contract suite (specs/unifs-testkit.md §4.3, §6.2). It awaits
//! each provider future and never polls on a timer; a case whose required
//! earlier case did not pass reports `skipped_dependency` and makes no
//! provider call (spec §6.2).

mod cancel;
mod cleanup;
mod delete;
mod download;
mod duplicates_list;
mod ensure;
mod identity;
mod support;
mod upload;

use std::sync::Arc;

use unifs_provider_api::{
    DisplayIdentifier, LocationKind, ProviderFactory, ProviderObjectId, StorageProvider,
};

use cancel::{case_cancel_list, case_cancel_read, case_cancel_send};
use cleanup::case_cleanup;
use delete::{case_delete_missing, case_delete_one};
use download::{case_download_full, case_download_missing, case_download_range, case_stat_missing};
use duplicates_list::{case_find_duplicates, case_list_missing_location, case_list_pages};
use ensure::case_ensure;
use identity::{case_account_info, case_capabilities, case_identify, case_restore};
use upload::{
    case_finish_incomplete, case_resume_bad_offset, case_resume_partial, case_upload_empty,
    case_upload_hidden, case_upload_short,
};

use crate::error::Error;
use crate::input::{validate_input, ContractInput};
use crate::report::{CaseRow, ContractReport, Outcome};

/// Case names in section 6.2 order, fixed for v1 (spec §5.4). Index 0 is
/// unused: case numbers start at 1 and index the table directly.
const CASE_NAMES: [&str; 27] = [
    "",
    "identify",
    "capabilities",
    "account_info",
    "restore",
    "ensure_data",
    "ensure_vault",
    "ensure_recovery",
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
    /// The validated name prefix (spec §5.3).
    prefix: Vec<u8>,
    /// Case 3's display identifier, which case 4's restore must match.
    display: Option<DisplayIdentifier>,
    /// The managed folder ids from cases 5 through 7 (spec §6.2).
    data_id: Option<ProviderObjectId>,
    vault_id: Option<ProviderObjectId>,
    recovery_id: Option<ProviderObjectId>,
    /// The objects this run finished, by suite name (spec §6.2.4, §6.2.6).
    finished: Vec<(&'static str, ProviderObjectId)>,
    /// Case 2's reported piece alignment (spec §6.2.1, used by cases 11–13).
    alignment: Option<u64>,
    /// Case 2's reported range-read flag (spec §6.2.1, used by case 15).
    range_reads: Option<bool>,
    /// The validated page cap (spec §5.3, used by case 19).
    page_cap: u64,
    /// The payload byte of each finished `dup` object (spec §6.2.4, case 21).
    dup_payloads: Vec<(ProviderObjectId, u8)>,
    /// The ids case 21 deleted; case 22 and cleanup skip them (spec §6.2).
    deleted: Vec<ProviderObjectId>,
    /// Case 4's restored provider (spec §6.2, used by cases 11–13).
    restored: Option<Box<dyn StorageProvider>>,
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
        prefix: input.prefix,
        display: None,
        data_id: None,
        vault_id: None,
        recovery_id: None,
        finished: Vec::new(),
        alignment: None,
        range_reads: None,
        page_cap: input.page_cap,
        dup_payloads: Vec::new(),
        deleted: Vec::new(),
        restored: None,
    };
    let mut rows: Vec<CaseRow> = Vec::new();

    // Runs one case when its required earlier cases passed; otherwise the row is
    // `skipped_dependency` and no provider call happens (spec §6.2). A required
    // case passed when its own row, already pushed, is a passed row.
    macro_rules! step {
        ($n:literal, $deps:expr, $body:expr) => {{
            let deps: &[usize] = &$deps;
            let run = deps.iter().all(|&d| {
                rows.iter().any(|row| {
                    Some(row.case) == CASE_NAMES.get(d).copied() && row.outcome == Outcome::Passed
                })
            });
            let row = if run { $body } else { CaseRow::skipped(CASE_NAMES[$n]) };
            rows.push(row);
        }};
    }

    step!(1, [], case_identify(ctx.factory.as_ref()));
    step!(2, [], case_capabilities(&mut ctx).await);
    step!(3, [], case_account_info(&mut ctx).await);
    step!(4, [], case_restore(&mut ctx).await);
    step!(5, [], {
        let (row, id) =
            case_ensure(ctx.provider.as_ref(), LocationKind::Data, "ensure_data", &[]).await;
        ctx.data_id = id;
        row
    });
    step!(6, [], {
        let others: Vec<&ProviderObjectId> = ctx.data_id.iter().collect();
        let (row, id) =
            case_ensure(ctx.provider.as_ref(), LocationKind::Vault, "ensure_vault", &others).await;
        ctx.vault_id = id;
        row
    });
    step!(7, [], {
        let others: Vec<&ProviderObjectId> =
            ctx.data_id.iter().chain(ctx.vault_id.iter()).collect();
        let (row, id) =
            case_ensure(ctx.provider.as_ref(), LocationKind::Recovery, "ensure_recovery", &others)
                .await;
        ctx.recovery_id = id;
        row
    });
    step!(8, [5], {
        match ctx.data_id.clone() {
            Some(data_id) => case_upload_empty(&mut ctx, &data_id).await,
            None => CaseRow::skipped("upload_empty"),
        }
    });
    step!(9, [5], {
        match ctx.data_id.clone() {
            Some(data_id) => case_upload_short(&mut ctx, &data_id).await,
            None => CaseRow::skipped("upload_short"),
        }
    });
    step!(10, [5], {
        match ctx.data_id.clone() {
            Some(data_id) => case_upload_hidden(&mut ctx, &data_id).await,
            None => CaseRow::skipped("upload_hidden"),
        }
    });
    step!(11, [5, 4, 2], case_resume_partial(&mut ctx).await);
    step!(12, [5, 2], case_resume_bad_offset(&mut ctx).await);
    step!(13, [5], case_finish_incomplete(&mut ctx).await);
    step!(14, [9], case_download_full(&mut ctx).await);
    step!(15, [2, 9], case_download_range(&mut ctx).await);
    step!(16, [], case_download_missing(&mut ctx).await);
    step!(17, [], case_stat_missing(&mut ctx).await);
    step!(18, [5], case_find_duplicates(&mut ctx).await);
    step!(19, [5], case_list_pages(&mut ctx).await);
    step!(20, [5], case_list_missing_location(&mut ctx).await);
    step!(21, [5, 18], case_delete_one(&mut ctx).await);
    step!(22, [5, 21], case_delete_missing(&mut ctx).await);
    step!(23, [5], case_cancel_send(&mut ctx).await);
    step!(24, [5, 9], case_cancel_read(&mut ctx).await);
    step!(25, [5], case_cancel_list(&mut ctx).await);
    // Case 26 always runs (spec §6.2).
    step!(26, [], case_cleanup(&mut ctx).await);

    Ok(ContractReport { rows })
}
