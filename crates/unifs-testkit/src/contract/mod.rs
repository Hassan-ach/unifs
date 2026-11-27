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

struct Ctx {
    factory: Arc<dyn ProviderFactory>,
    provider: Box<dyn StorageProvider>,
    credentials: Vec<u8>,

    prefix: Vec<u8>,

    display: Option<DisplayIdentifier>,

    data_id: Option<ProviderObjectId>,
    vault_id: Option<ProviderObjectId>,
    recovery_id: Option<ProviderObjectId>,

    finished: Vec<(&'static str, ProviderObjectId)>,

    alignment: Option<u64>,

    range_reads: Option<bool>,

    page_cap: u64,

    dup_payloads: Vec<(ProviderObjectId, u8)>,

    deleted: Vec<ProviderObjectId>,

    restored: Option<Box<dyn StorageProvider>>,
}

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

    step!(26, [], case_cleanup(&mut ctx).await);

    Ok(ContractReport { rows })
}
