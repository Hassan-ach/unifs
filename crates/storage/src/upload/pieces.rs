use super::{feed::*, *};

use provider_api::{piece_accepted, CancelFlag, LocationKind, ProviderObjectId, StorageProvider};
use support::{Clock, RetryPolicy, Rng};

use crate::error::Error;
use crate::event::{ProgressPhase, ProgressSink, RetryControl};
use crate::ids::OperationId;
use crate::journal::{JournalStore, UploadEvent, UploadJournal, UploadPartJournal};
use crate::placement::PartPlan;
use crate::ports::{plan_retry, Providers};
use crate::reservation::release_plan;
use crate::transform::StoredHasher;
use crate::verify::Md5Hasher;

pub(super) fn aligned_piece_size(piece_size: u32, alignment: u64) -> Result<u64, Error> {
    if alignment == 0 {
        return Err(Error::PieceRule);
    }
    let requested = u64::from(piece_size);
    let aligned = (requested / alignment) * alignment;
    if aligned == 0 {
        return Err(Error::PieceRule);
    }
    Ok(aligned)
}

pub(super) async fn ensure_data_location(
    provider: &dyn StorageProvider,
    cancel: &CancelFlag,
    policy: &RetryPolicy,
    rng: &mut dyn Rng,
    retry: &dyn RetryControl,
) -> Result<ProviderObjectId, Error> {
    let mut attempt = 0u32;
    loop {
        crate::error::check_cancel(cancel)?;
        match provider.ensure_location(LocationKind::Data).await {
            Ok(location) => return Ok(location),
            Err(error) => {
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

#[allow(clippy::too_many_arguments)]
pub(super) async fn stream_pieces(
    session: &mut dyn provider_api::UploadSession,
    part: &PartPlan,
    feed: &mut dyn StoredFeed,
    initial_offset: u64,
    alignment: u64,
    piece_size: u32,
    policy: &RetryPolicy,
    rng: &mut dyn Rng,
    retry: &dyn RetryControl,
    cancel: &CancelFlag,
    journal: &mut UploadJournal,
    journal_store: &dyn JournalStore,
    progress: &dyn ProgressSink,
    operation_id: OperationId,
    total: u64,
    clock: &dyn Clock,
    mut part_hasher: Option<&mut dyn StoredHasher>,
    mut part_md5: Option<&mut Md5Hasher>,
    mut object_hasher: Option<&mut dyn StoredHasher>,
) -> Result<u64, Error> {
    let aligned = aligned_piece_size(piece_size, alignment)?;
    let mut offset = initial_offset;
    let mut attempt = 0u32;
    if offset > part.byte_length {
        return Err(Error::OffsetMismatch { expected: part.byte_length, actual: offset });
    }
    feed.skip(offset)?;
    let mut buffer: Vec<u8> = Vec::new();
    let mut buffer_start = offset;
    while offset < part.byte_length {
        if buffer.is_empty() {
            let remaining = part.byte_length - offset;
            let length = remaining.min(aligned);
            feed.fill(length, &mut buffer)?;
            let filled = u64::try_from(buffer.len()).map_err(|_| Error::InvalidLayout)?;
            if filled != length {
                return Err(Error::InvalidLayout);
            }
            buffer_start = offset;
            if let Some(hasher) = part_hasher.as_mut() {
                hasher.update(&buffer);
            }
            if let Some(hasher) = part_md5.as_mut() {
                hasher.update(&buffer);
            }
            if let Some(hasher) = object_hasher.as_mut() {
                hasher.update(&buffer);
            }
        }
        let skip = usize::try_from(offset - buffer_start).map_err(|_| Error::InvalidLayout)?;
        let piece = buffer.get(skip..).ok_or(Error::InvalidLayout)?;
        let length = u64::try_from(piece.len()).map_err(|_| Error::InvalidLayout)?;
        piece_accepted(alignment, part.byte_length, offset, length)?;
        let buffer_end =
            buffer_start.saturating_add(u64::try_from(buffer.len()).unwrap_or(u64::MAX));
        crate::error::check_cancel(cancel)?;
        match session.send_piece(offset, piece, cancel).await {
            Ok(confirmed) => {
                if confirmed != offset + length {
                    return Err(Error::OffsetMismatch {
                        expected: offset + length,
                        actual: confirmed,
                    });
                }
                offset = confirmed;
                if offset == buffer_end {
                    buffer.clear();
                }
                journal.apply(
                    UploadEvent::PieceSent {
                        part_index: part.part_index.0,
                        confirmed_offset: offset,
                    },
                    now(clock)?,
                )?;
                save(journal_store, journal)?;
                emit(
                    progress,
                    operation_id,
                    ProgressPhase::Uploading,
                    part.byte_offset.saturating_add(offset),
                    total,
                );
                attempt = 0;
            }
            Err(error) => {
                crate::error::check_cancel(cancel)?;
                let wrapped = Error::Provider(error);
                if plan_retry(&wrapped, attempt, policy, rng, retry).await? {
                    attempt = attempt.saturating_add(1);
                    let confirmed = session.confirmed_offset().await?;
                    if confirmed < offset || confirmed > offset + length {
                        return Err(Error::OffsetMismatch {
                            expected: offset + length,
                            actual: confirmed,
                        });
                    }
                    offset = confirmed;
                    if offset == buffer_end {
                        buffer.clear();
                    }
                    journal.apply(
                        UploadEvent::PieceSent {
                            part_index: part.part_index.0,
                            confirmed_offset: offset,
                        },
                        now(clock)?,
                    )?;
                    save(journal_store, journal)?;
                    continue;
                }
                return Err(wrapped);
            }
        }
    }
    Ok(offset)
}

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

pub(super) async fn rollback_upload(
    journal: &mut UploadJournal,
    ports: &mut UploadPorts<'_>,
    providers: &Providers<'_>,
    policy: &RetryPolicy,
) -> Result<(), Error> {
    abort_unfinished_sessions(journal, providers).await;
    let mut first_failure: Option<Error> = None;
    for part in &journal.parts {
        let Some(object_id) = &part.provider_object_id else {
            continue;
        };
        let deleted = match providers.get(&part.plan.account_id) {
            Ok(provider) => {
                delete_part_object(provider, object_id, policy, ports.rng, ports.cleanup_retry)
                    .await
            }
            Err(error) => Err(error),
        };
        if let Err(error) = deleted {
            first_failure.get_or_insert(error);
        }
    }
    if let Some(error) = first_failure {
        return Err(error);
    }
    release_plan(ports.reservations, &journal.operation_id)?;
    let at = now(ports.clock)?;
    journal.apply(UploadEvent::Rollback, at)?;
    save(ports.journal, journal)
}
