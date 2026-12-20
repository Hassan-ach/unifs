use super::{feed::*, pieces::*, *};

use provider_api::{ProviderObjectId, StorageProvider, UploadToken};
use support::{Clock, RetryPolicy, Rng};

use crate::error::Error;
use crate::event::{ProgressPhase, ProgressSink, RetryControl};
use crate::ids::{random_object_name, OperationId};
use crate::journal::{JournalStore, UploadEvent, UploadJournal, UploadState};
use crate::placement::{plan_placement, PartPlan};
use crate::ports::{plan_retry, CommittedPart, Providers, StorageChange};
use crate::reservation::reserve_plan;
use crate::transform::{hash_bytes, HasherFactory};
use crate::verify::{md5_hash, verify_uploaded_part, Md5Hasher};

pub async fn upload(
    request: UploadRequest<'_>,
    ports: UploadPorts<'_>,
    providers: &Providers<'_>,
) -> Result<UploadOutcome, Error> {
    let mut source = SliceSource::new(request.plaintext);
    let streaming = StreamingUploadRequest {
        operation_id: request.operation_id,
        file_id: request.file_id,
        profile: request.profile,
        key: request.key,
        mime: request.mime,
        accounts: request.accounts,
        piece_size: request.piece_size,
        retry_policy: request.retry_policy,
        cancel: request.cancel,
    };
    upload_stream(streaming, &mut source, ports, providers).await
}

pub async fn upload_stream(
    request: StreamingUploadRequest<'_>,
    source: &mut dyn PlaintextSource,
    mut ports: UploadPorts<'_>,
    providers: &Providers<'_>,
) -> Result<UploadOutcome, Error> {
    crate::error::check_cancel(request.cancel)?;
    let stored_size = ports.crypto.stored_size(&request.profile)?;
    let encoder = ports.crypto.encoder(&request.profile, request.key, ports.rng)?;
    let read_size = usize::try_from(request.piece_size).unwrap_or(usize::MAX);
    let mut feed = EncodedFeed::new(source, encoder, read_size);
    let mut object_hasher = ports.hasher.hasher();
    let plan = plan_placement(stored_size, &request.accounts)?;
    crate::verify::validate_part_plans(&plan.parts, stored_size)?;
    let started = now(ports.clock)?;
    let mut journal = UploadJournal::start(request.operation_id, request.file_id, &plan, started);
    save(ports.journal, &journal)?;
    emit(ports.progress, request.operation_id, ProgressPhase::Planned, 0, stored_size);

    let outcome: Result<UploadOutcome, Error> = async {
        let effect = journal.apply(UploadEvent::Reserve, now(ports.clock)?)?;
        let _ = effect;
        reserve_plan(ports.reservations, &journal.operation_id, &plan)?;
        save(ports.journal, &journal)?;
        emit(ports.progress, request.operation_id, ProgressPhase::Reserved, 0, stored_size);
        if plan.parts.is_empty() {
            journal.apply(UploadEvent::PartsVerified, now(ports.clock)?)?;
            save(ports.journal, &journal)?;
        }
        let mut committed = Vec::new();
        for part in &plan.parts {
            crate::error::check_cancel(request.cancel)?;
            let provider = providers.get(&part.account_id)?;
            let capabilities = provider.capabilities()?;
            let location = ensure_data_location(
                provider,
                request.cancel,
                &request.retry_policy,
                ports.rng,
                ports.retry,
            )
            .await?;
            let names = random_object_name(ports.rng)?;
            let mut attempt = 0u32;
            let mut session = loop {
                crate::error::check_cancel(request.cancel)?;
                match provider
                    .begin_upload(&location, &names.provider, part.byte_length, request.mime)
                    .await
                {
                    Ok(session) => break session,
                    Err(error) => {
                        let wrapped = Error::Provider(error);
                        if plan_retry(
                            &wrapped,
                            attempt,
                            &request.retry_policy,
                            ports.rng,
                            ports.retry,
                        )
                        .await?
                        {
                            attempt = attempt.saturating_add(1);
                            continue;
                        }
                        return Err(wrapped);
                    }
                }
            };
            let token = session.token().clone();
            journal.apply(
                UploadEvent::BeginPart {
                    part_index: part.part_index.0,
                    cloud_object_name: names.cloud,
                    token,
                },
                now(ports.clock)?,
            )?;
            save(ports.journal, &journal)?;
            let mut part_hasher = ports.hasher.hasher();
            let mut part_md5 = Md5Hasher::new();
            let offset = stream_pieces(
                session.as_mut(),
                part,
                &mut feed,
                0,
                capabilities.piece_alignment,
                request.piece_size,
                &request.retry_policy,
                ports.rng,
                ports.retry,
                request.cancel,
                &mut journal,
                ports.journal,
                ports.progress,
                request.operation_id,
                stored_size,
                ports.clock,
                Some(part_hasher.as_mut()),
                Some(&mut part_md5),
                Some(object_hasher.as_mut()),
            )
            .await?;
            if offset != part.byte_length {
                return Err(Error::UploadIncomplete { confirmed: offset, total: part.byte_length });
            }
            crate::error::check_cancel(request.cancel)?;
            let info = session.finish().await?;
            let provider_object_id = ProviderObjectId::parse_bytes(&info.provider_object_id)
                .map_err(|_| Error::InvalidLayout)?;
            let expected_md5 = part_md5.finish();
            let part_hash = part_hasher.finish();
            journal.apply(
                UploadEvent::PartFinished {
                    part_index: part.part_index.0,
                    provider_object_id: provider_object_id.clone(),
                    provider_hash: info.checksum.clone(),
                    provider_modified_at: info.modified_at.clone(),
                    app_hash: part_hash.clone(),
                },
                now(ports.clock)?,
            )?;
            save(ports.journal, &journal)?;
            verify_uploaded_part(part.byte_length, &expected_md5, &info)?;
            let committed_part = CommittedPart {
                part_index: part.part_index,
                byte_offset: part.byte_offset,
                byte_length: part.byte_length,
                account_id: part.account_id,
                provider_object_id,
                cloud_object_name: names.cloud,
                provider_hash: info.checksum.clone(),
                app_hash: part_hash,
                provider_modified_at: info.modified_at.clone(),
                status: types::PartStatus::Verified,
            };
            committed.push(committed_part);
        }
        feed.drain()?;
        let app_hash = object_hasher.finish();
        if !plan.parts.is_empty() {
            journal.apply(UploadEvent::PartsVerified, now(ports.clock)?)?;
            save(ports.journal, &journal)?;
        }
        emit(
            ports.progress,
            request.operation_id,
            ProgressPhase::Verifying,
            stored_size,
            stored_size,
        );
        ports.commit.commit(&StorageChange::Upload {
            operation_id: request.operation_id,
            file_id: request.file_id,
            stored_size,
            app_hash: app_hash.clone(),
            parts: committed.clone(),
        })?;
        emit(ports.progress, request.operation_id, ProgressPhase::Done, stored_size, stored_size);
        Ok(UploadOutcome {
            file_id: request.file_id,
            stored_size,
            app_hash,
            parts: committed,
            journal: journal.clone(),
        })
    }
    .await;

    match outcome {
        Ok(outcome) => Ok(outcome),
        Err(error) => {
            if matches!(
                journal.state,
                UploadState::Planned
                    | UploadState::Reserved
                    | UploadState::Uploading
                    | UploadState::PartsVerified
            ) {
                if let Err(rollback_error) =
                    rollback_upload(&mut journal, &mut ports, providers, &request.retry_policy)
                        .await
                {
                    tracing::warn!(
                        code = rollback_error.code(),
                        "upload rollback cleanup failed; the journal remains recoverable"
                    );
                }
            }
            Err(error)
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn resume_part(
    provider: &dyn StorageProvider,
    token: &UploadToken,
    persisted_offset: u64,
    part: &PartPlan,
    part_bytes: &[u8],
    piece_size: u32,
    policy: &RetryPolicy,
    rng: &mut dyn Rng,
    retry: &dyn RetryControl,
    cancel: &provider_api::CancelFlag,
    journal: &mut UploadJournal,
    journal_store: &dyn JournalStore,
    progress: &dyn ProgressSink,
    operation_id: OperationId,
    total: u64,
    clock: &dyn Clock,
    hasher: &dyn HasherFactory,
) -> Result<FinishedPart, Error> {
    crate::error::check_cancel(cancel)?;
    let capabilities = provider.capabilities()?;
    let mut attempt = 0u32;
    let mut session = loop {
        crate::error::check_cancel(cancel)?;
        match provider.resume_upload(token).await {
            Ok(session) => break session,
            Err(error) => {
                let wrapped = Error::Provider(error);
                if plan_retry(&wrapped, attempt, policy, rng, retry).await? {
                    attempt = attempt.saturating_add(1);
                    continue;
                }
                return Err(wrapped);
            }
        }
    };
    let confirmed = session.confirmed_offset().await?;
    if confirmed < persisted_offset || confirmed > part.byte_length {
        return Err(Error::OffsetMismatch { expected: persisted_offset, actual: confirmed });
    }
    let mut feed = SliceFeed::new(part_bytes);
    let offset = stream_pieces(
        session.as_mut(),
        part,
        &mut feed,
        confirmed,
        capabilities.piece_alignment,
        piece_size,
        policy,
        rng,
        retry,
        cancel,
        journal,
        journal_store,
        progress,
        operation_id,
        total,
        clock,
        None,
        None,
        None,
    )
    .await?;
    if offset != part.byte_length {
        return Err(Error::UploadIncomplete { confirmed: offset, total: part.byte_length });
    }
    crate::error::check_cancel(cancel)?;
    let info = session.finish().await?;
    let expected_md5 = md5_hash(part_bytes);
    verify_uploaded_part(part.byte_length, &expected_md5, &info)?;
    let app_hash = hash_bytes(hasher, part_bytes);
    Ok(FinishedPart { provider_hash: info.checksum.clone(), info, app_hash })
}
