use provider_api::CancelFlag;
use support::{Clock, RetryPolicy, Rng};
use types::{FileId, Timestamp};

use crate::error::Error;
use crate::event::{ProgressEvent, ProgressPhase, ProgressSink, RetryControl};
use crate::ids::OperationId;
use crate::journal::{
    DeleteEvent, DeleteJournal, DeletePartLocation, DeleteState, JournalRecord, JournalStore,
};
use crate::ports::{plan_retry, CommitSink, Providers, StorageChange};

pub struct DeleteRequest<'a> {
    pub operation_id: OperationId,
    pub file_id: FileId,
    pub parts: Vec<DeletePartLocation>,
    pub retry_policy: RetryPolicy,
    pub cancel: &'a CancelFlag,
}

pub struct DeletePorts<'a> {
    pub journal: &'a dyn JournalStore,
    pub clock: &'a dyn Clock,
    pub rng: &'a mut dyn Rng,
    pub commit: &'a dyn CommitSink,
    pub progress: &'a dyn ProgressSink,
    pub retry: &'a dyn RetryControl,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeleteOutcome {
    pub file_id: FileId,
    pub deleted_parts: usize,
    pub journal: DeleteJournal,
}

fn now(clock: &dyn Clock) -> Result<Timestamp, Error> {
    Ok(clock.now()?)
}

fn save(store: &dyn JournalStore, journal: &DeleteJournal) -> Result<(), Error> {
    store.save(&JournalRecord::Delete(journal.clone()))
}

fn emit(
    sink: &dyn ProgressSink,
    operation_id: OperationId,
    phase: ProgressPhase,
    completed: u64,
    total: u64,
) {
    sink.emit(&ProgressEvent {
        operation_id,
        phase,
        completed_bytes: completed,
        total_bytes: total,
    });
}

async fn delete_one(
    provider: &dyn provider_api::StorageProvider,
    provider_object_id: &types::ProviderObjectId,
    policy: &RetryPolicy,
    rng: &mut dyn Rng,
    retry: &dyn RetryControl,
    cancel: &CancelFlag,
) -> Result<(), Error> {
    let mut attempt = 0u32;
    loop {
        crate::error::check_cancel(cancel)?;
        match provider.delete_object(provider_object_id).await {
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

async fn drive_delete(
    journal: &mut DeleteJournal,
    ports: &mut DeletePorts<'_>,
    providers: &Providers<'_>,
    request: &DeleteRequest<'_>,
) -> Result<DeleteOutcome, Error> {
    crate::error::check_cancel(request.cancel)?;
    save(ports.journal, journal)?;
    emit(ports.progress, request.operation_id, ProgressPhase::Planned, 0, 0);
    if journal.state == DeleteState::Planned {
        let _ = journal.apply(DeleteEvent::Marked, now(ports.clock)?)?;
        ports.commit.commit(&StorageChange::DeleteMarked {
            operation_id: request.operation_id,
            file_id: request.file_id,
        })?;
        save(ports.journal, journal)?;
        emit(ports.progress, request.operation_id, ProgressPhase::Deleting, 0, 0);
    }
    if matches!(journal.state, DeleteState::MarkedDeleting) {
        for part in &journal.parts {
            crate::error::check_cancel(request.cancel)?;
            let provider = providers.get(&part.account_id)?;
            delete_one(
                provider,
                &part.provider_object_id,
                &request.retry_policy,
                ports.rng,
                ports.retry,
                request.cancel,
            )
            .await?;
        }
        let _ = journal.apply(DeleteEvent::PartsDeleted, now(ports.clock)?)?;
        save(ports.journal, journal)?;
    }
    if matches!(journal.state, DeleteState::PartsDeleted) {
        ports.commit.commit(&StorageChange::DeleteRemoved {
            operation_id: request.operation_id,
            file_id: request.file_id,
        })?;
        let _ = journal.apply(DeleteEvent::NodeRemoved, now(ports.clock)?)?;
        save(ports.journal, journal)?;
    }
    emit(ports.progress, request.operation_id, ProgressPhase::Done, 0, 0);
    Ok(DeleteOutcome {
        file_id: request.file_id,
        deleted_parts: journal.parts.len(),
        journal: journal.clone(),
    })
}

pub fn finish_delete(
    journal: &mut DeleteJournal,
    store: &dyn JournalStore,
    now: Timestamp,
) -> Result<(), Error> {
    if journal.state == DeleteState::NodeRemoved {
        journal.apply(DeleteEvent::Finish, now)?;
        save(store, journal)?;
    }
    Ok(())
}

pub async fn delete_objects(
    request: DeleteRequest<'_>,
    mut ports: DeletePorts<'_>,
    providers: &Providers<'_>,
) -> Result<DeleteOutcome, Error> {
    let mut journal = DeleteJournal::start(
        request.operation_id,
        request.file_id,
        request.parts.clone(),
        now(ports.clock)?,
    );
    drive_delete(&mut journal, &mut ports, providers, &request).await
}

pub async fn resume_delete(
    operation_id: OperationId,
    retry_policy: RetryPolicy,
    cancel: &CancelFlag,
    mut ports: DeletePorts<'_>,
    providers: &Providers<'_>,
) -> Result<DeleteOutcome, Error> {
    let record = ports.journal.load(&operation_id)?.ok_or(Error::JournalMissing)?;
    let JournalRecord::Delete(mut journal) = record else {
        return Err(Error::JournalMissing);
    };
    let request = DeleteRequest {
        operation_id,
        file_id: journal.file_id,
        parts: journal.parts.clone(),
        retry_policy,
        cancel,
    };
    drive_delete(&mut journal, &mut ports, providers, &request).await
}
