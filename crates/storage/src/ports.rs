use provider_api::StorageProvider;
use support::{retry_decision_with_jitter, RetryAction, RetryPolicy, Rng};
use types::{
    AccountId, AppHash, CloudObjectName, FileId, PartIndex, PartStatus, ProviderHash,
    ProviderObjectId, ProviderTimestamp,
};

use crate::error::Error;
use crate::event::RetryControl;
use crate::ids::OperationId;
use crate::journal::RelocationKind;
use crate::placement::MigrationSegment;

pub struct Providers<'a> {
    entries: Vec<(AccountId, &'a dyn StorageProvider)>,
}

impl<'a> Providers<'a> {
    #[must_use]
    pub fn new(entries: Vec<(AccountId, &'a dyn StorageProvider)>) -> Self {
        Self { entries }
    }

    pub fn get(&self, account_id: &AccountId) -> Result<&'a dyn StorageProvider, Error> {
        self.entries
            .iter()
            .find(|(id, _)| id == account_id)
            .map(|(_, provider)| *provider)
            .ok_or(Error::MissingProvider { account_id: *account_id })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommittedPart {
    pub part_index: PartIndex,
    pub byte_offset: u64,
    pub byte_length: u64,
    pub account_id: AccountId,
    pub provider_object_id: ProviderObjectId,
    pub cloud_object_name: CloudObjectName,
    pub provider_hash: Option<ProviderHash>,
    pub app_hash: AppHash,
    pub provider_modified_at: ProviderTimestamp,
    pub status: PartStatus,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StorageChange {
    Upload {
        operation_id: OperationId,
        file_id: FileId,
        stored_size: u64,
        app_hash: AppHash,
        parts: Vec<CommittedPart>,
    },
    DeleteMarked {
        operation_id: OperationId,
        file_id: FileId,
    },
    DeleteRemoved {
        operation_id: OperationId,
        file_id: FileId,
    },
    RelocationCommitted {
        operation_id: OperationId,
        kind: RelocationKind,
        segments: Vec<MigrationSegment>,
    },
    RelocationOldPartsDeleted {
        operation_id: OperationId,
    },
}

pub trait CommitSink {
    fn commit(&self, change: &StorageChange) -> Result<(), Error>;
}

pub fn decide_retry(
    error: &Error,
    attempt: u32,
    policy: &RetryPolicy,
    rng: &mut dyn Rng,
) -> Result<RetryAction, Error> {
    Ok(retry_decision_with_jitter(
        error.stable_kind(),
        attempt,
        error.retry_after_ms(),
        policy,
        rng,
    )?)
}

fn decision_label(decision: RetryAction) -> (&'static str, u64) {
    match decision {
        RetryAction::Retry { delay_ms } => ("retry", delay_ms),
        RetryAction::Wait { delay_ms } => ("wait", delay_ms),
        RetryAction::Fail => ("fail", 0),
        RetryAction::UserActionRequired => ("user_action", 0),
    }
}

pub async fn plan_retry(
    error: &Error,
    attempt: u32,
    policy: &RetryPolicy,
    rng: &mut dyn Rng,
    control: &dyn RetryControl,
) -> Result<bool, Error> {
    let decision = decide_retry(error, attempt, policy, rng)?;
    let (label, delay_ms) = decision_label(decision);
    tracing::debug!(
        attempt,
        max_retries = policy.max_retries(),
        error_code = %error.code(),
        error_kind = ?error.stable_kind(),
        retry_after_ms = error.retry_after_ms(),
        decision = %label,
        delay_ms,
        "retry.decision"
    );
    match decision {
        RetryAction::Retry { delay_ms } | RetryAction::Wait { delay_ms } => {
            control.before_retry(delay_ms).await?;
            Ok(true)
        }
        RetryAction::Fail | RetryAction::UserActionRequired => Ok(false),
    }
}
