use provider_api::{ProviderObjectId, StorageProvider};
use support::{RetryPolicy, Rng};

use crate::error::Error;
use crate::event::RetryControl;
use crate::journal::{UploadJournal, UploadPartJournal};
use crate::ports::{plan_retry, Providers};

async fn delete_part_object(
    provider: &dyn StorageProvider,
    object_id: &ProviderObjectId,
    policy: &RetryPolicy,
    rng: &mut dyn Rng,
    retry: &dyn RetryControl,
) -> Result<(), Error> {
    let mut attempt = 0u32;
    loop {
        match provider.delete_object(object_id).await {
            Ok(()) => return Ok(()),
            Err(error) => {
                if error.code() == "provider.delete.not_found" {
                    return Ok(());
                }
                let wrapped = Error::Provider(error);
                if plan_retry(&wrapped, attempt, policy, rng, retry).await? {
                    attempt = attempt.saturating_add(1);
                    continue;
                }
                return Err(wrapped);
            }
        }
    }
}

fn warn_session_abort(code: &str, part: &UploadPartJournal) {
    tracing::warn!(
        code,
        part_index = part.plan.part_index.0,
        account = %part.plan.account_id,
        "upload session abort failed; continuing with part cleanup"
    );
}

async fn abort_unfinished_sessions(journal: &UploadJournal, providers: &Providers<'_>) {
    for part in &journal.parts {
        if part.provider_object_id.is_some() {
            continue;
        }
        let Some(token) = part.token.as_ref() else {
            continue;
        };
        let provider = match providers.get(&part.plan.account_id) {
            Ok(provider) => provider,
            Err(error) => {
                warn_session_abort(error.code(), part);
                continue;
            }
        };
        match provider.resume_upload(token).await {
            Ok(session) => {
                if let Err(error) = session.abort().await {
                    warn_session_abort(error.code(), part);
                }
            }
            Err(error) => warn_session_abort(error.code(), part),
        }
    }
}

pub async fn cleanup_upload(
    journal: &UploadJournal,
    providers: &Providers<'_>,
    referenced: &[ProviderObjectId],
    policy: &RetryPolicy,
    rng: &mut dyn Rng,
    retry: &dyn RetryControl,
) -> Result<(), Error> {
    abort_unfinished_sessions(journal, providers).await;
    let mut first_failure: Option<Error> = None;
    for part in &journal.parts {
        let Some(object_id) = &part.provider_object_id else {
            continue;
        };
        if referenced.contains(object_id) {
            continue;
        }
        let deleted = match providers.get(&part.plan.account_id) {
            Ok(provider) => delete_part_object(provider, object_id, policy, rng, retry).await,
            Err(error) => Err(error),
        };
        if let Err(error) = deleted {
            first_failure.get_or_insert(error);
        }
    }
    match first_failure {
        Some(error) => Err(error),
        None => Ok(()),
    }
}
