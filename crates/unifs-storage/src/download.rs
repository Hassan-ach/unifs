use unifs_provider_api::{validate_chunk_size, ByteRange, CancelFlag, StorageProvider};
use unifs_support::{Clock, RetryPolicy, Rng};
use unifs_types::{AppHash, FileId, PartRecord, Timestamp};

use crate::error::Error;
use crate::event::{
    FlagReason, FlagSink, ProgressEvent, ProgressPhase, ProgressSink, RetryControl,
};
use crate::ids::OperationId;
use crate::journal::{DownloadEvent, DownloadJournal, JournalRecord, JournalStore};
use crate::ports::plan_retry;
use crate::transform::{CryptoTransform, HasherFactory, ObjectProfile};
use crate::verify::{plan_download_ranges, validate_part_records, verify_part_metadata};

pub struct DownloadRequest<'a> {
    pub operation_id: OperationId,
    pub file_id: FileId,
    pub profile: ObjectProfile,
    pub key: Option<&'a unifs_crypto::SecretKey>,
    pub parts: &'a [PartRecord],
    pub range: Option<ByteRange>,
    pub chunk_size: u64,
    pub retry_policy: RetryPolicy,
}

pub struct DownloadPorts<'a> {
    pub journal: &'a dyn JournalStore,
    pub clock: &'a dyn Clock,
    pub rng: &'a mut dyn Rng,
    pub hasher: &'a dyn HasherFactory,
    pub crypto: &'a dyn CryptoTransform,
    pub progress: &'a dyn ProgressSink,
    pub flags: &'a dyn FlagSink,
    pub retry: &'a dyn RetryControl,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadOutcome {
    pub file_id: FileId,
    pub plaintext: Vec<u8>,
    pub parts: Vec<PartRecord>,
    pub flagged: Option<FlagReason>,
}

fn now(clock: &dyn Clock) -> Result<Timestamp, Error> {
    Ok(clock.now()?)
}

fn save(store: &dyn JournalStore, journal: &DownloadJournal) -> Result<(), Error> {
    store.save(&JournalRecord::Download(journal.clone()))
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

fn flag_for(error: &Error) -> FlagReason {
    match error {
        Error::ProviderSizeMismatch { .. } => FlagReason::ProviderSizeMismatch,
        Error::ChecksumMismatch => FlagReason::ChecksumMismatch,
        Error::MetadataMismatch => FlagReason::MetadataMismatch,
        Error::AppHashMismatch => FlagReason::AppHashMismatch,
        Error::DownloadShort { .. } => FlagReason::DownloadShort,
        _ => FlagReason::DecodeFailed,
    }
}

fn flag_outcome(
    journal: &mut DownloadJournal,
    ports: &DownloadPorts<'_>,
    request: &DownloadRequest<'_>,
    reason: FlagReason,
) -> Result<DownloadOutcome, Error> {
    let effect = journal.apply(DownloadEvent::Mismatch { reason }, now(ports.clock)?)?;
    save(ports.journal, journal)?;
    ports.flags.flag(&request.file_id, reason);
    emit(
        ports.progress,
        request.operation_id,
        ProgressPhase::Flagged,
        0,
        request.profile.plaintext_size,
    );
    let _ = effect;
    Ok(DownloadOutcome {
        file_id: request.file_id,
        plaintext: Vec::new(),
        parts: request.parts.to_vec(),
        flagged: Some(reason),
    })
}

async fn stat_with_retry(
    provider: &dyn StorageProvider,
    part: &PartRecord,
    policy: &RetryPolicy,
    rng: &mut dyn Rng,
    retry: &dyn RetryControl,
) -> Result<unifs_provider_api::ObjectInfo, Error> {
    let mut attempt = 0u32;
    loop {
        match provider.stat(&part.provider_object_id).await {
            Ok(info) => return Ok(info),
            Err(error) => {
                let wrapped = Error::Provider(error);
                if plan_retry(&wrapped, attempt, policy, rng, retry)? {
                    attempt = attempt.saturating_add(1);
                    continue;
                }
                return Err(wrapped);
            }
        }
    }
}

async fn open_with_retry<'a>(
    provider: &'a dyn StorageProvider,
    part: &'a PartRecord,
    range: Option<ByteRange>,
    policy: &RetryPolicy,
    rng: &mut dyn Rng,
    retry: &dyn RetryControl,
) -> Result<Box<dyn unifs_provider_api::DownloadBody>, Error> {
    let mut attempt = 0u32;
    loop {
        match provider.open_download(&part.provider_object_id, range).await {
            Ok(body) => return Ok(body),
            Err(error) => {
                let wrapped = Error::Provider(error);
                if plan_retry(&wrapped, attempt, policy, rng, retry)? {
                    attempt = attempt.saturating_add(1);
                    continue;
                }
                return Err(wrapped);
            }
        }
    }
}

async fn read_body_with_retry(
    body: &mut dyn unifs_provider_api::DownloadBody,
    chunk_size: u64,
    policy: &RetryPolicy,
    rng: &mut dyn Rng,
    retry: &dyn RetryControl,
    store: &mut Vec<u8>,
    hasher: &mut dyn crate::transform::StoredHasher,
) -> Result<u64, Error> {
    let cancel = CancelFlag::new();
    let mut attempt = 0u32;
    let before = store.len();
    loop {
        match body.read_chunk(chunk_size, &cancel).await {
            Ok(chunk) => {
                if chunk.is_empty() {
                    let delivered =
                        u64::try_from(store.len().saturating_sub(before)).unwrap_or(u64::MAX);
                    return Ok(delivered);
                }
                hasher.update(&chunk);
                store.extend_from_slice(&chunk);
                attempt = 0;
            }
            Err(error) => {
                let wrapped = Error::Provider(error);
                if plan_retry(&wrapped, attempt, policy, rng, retry)? {
                    attempt = attempt.saturating_add(1);
                    continue;
                }
                return Err(wrapped);
            }
        }
    }
}

pub async fn download(
    request: DownloadRequest<'_>,
    ports: DownloadPorts<'_>,
    providers: &crate::ports::Providers<'_>,
) -> Result<DownloadOutcome, Error> {
    let stored_size = request
        .parts
        .iter()
        .try_fold(0u64, |total, part| total.checked_add(part.byte_length))
        .ok_or(Error::InvalidLayout)?;
    validate_part_records(request.parts, stored_size)?;
    validate_chunk_size(request.chunk_size)?;
    if let Some(range) = request.range {
        let end = range.start.checked_add(range.max_len).ok_or(Error::InvalidLayout)?;
        if range.max_len == 0 || end > request.profile.plaintext_size {
            return Err(Error::InvalidLayout);
        }
        let _ = plan_download_ranges(request.parts, range.start, range.max_len)?;
    }
    let started = now(ports.clock)?;
    let mut journal = DownloadJournal::start(
        request.operation_id,
        request.file_id,
        u32::try_from(request.parts.len()).map_err(|_| Error::InvalidLayout)?,
        started,
    );
    save(ports.journal, &journal)?;
    emit(ports.progress, request.operation_id, ProgressPhase::Planned, 0, stored_size);

    for part in request.parts {
        let provider = providers.get(&part.account_id)?;
        let info =
            stat_with_retry(provider, part, &request.retry_policy, ports.rng, ports.retry).await?;
        if let Err(error) = verify_part_metadata(part, &info) {
            let reason = flag_for(&error);
            return flag_outcome(&mut journal, &ports, &request, reason);
        }
    }

    journal.apply(DownloadEvent::PartsChecked, now(ports.clock)?)?;
    save(ports.journal, &journal)?;
    journal.apply(DownloadEvent::StreamStarted, now(ports.clock)?)?;
    save(ports.journal, &journal)?;
    emit(ports.progress, request.operation_id, ProgressPhase::Downloading, 0, stored_size);

    let mut stored = Vec::with_capacity(usize::try_from(stored_size).unwrap_or(0));
    let mut completed = 0u64;
    for part in request.parts {
        let provider = providers.get(&part.account_id)?;
        let mut body =
            open_with_retry(provider, part, None, &request.retry_policy, ports.rng, ports.retry)
                .await?;
        let mut hasher = ports.hasher.hasher();
        let before = stored.len();
        let mut part_completed = 0u64;
        loop {
            let delivered = read_body_with_retry(
                body.as_mut(),
                request.chunk_size,
                &request.retry_policy,
                ports.rng,
                ports.retry,
                &mut stored,
                hasher.as_mut(),
            )
            .await?;
            if delivered == 0 {
                break;
            }
            part_completed = part_completed.saturating_add(delivered);
            completed = completed.saturating_add(delivered);
            emit(
                ports.progress,
                request.operation_id,
                ProgressPhase::Downloading,
                completed.min(stored_size),
                stored_size,
            );
        }
        let actual = u64::try_from(stored.len().saturating_sub(before)).unwrap_or(u64::MAX);
        if actual != part.byte_length || part_completed != part.byte_length {
            let reason = FlagReason::DownloadShort;
            return flag_outcome(&mut journal, &ports, &request, reason);
        }
        let app_hash: AppHash = hasher.finish();
        if let Some(recorded) = &part.app_hash {
            if &app_hash != recorded {
                return flag_outcome(&mut journal, &ports, &request, FlagReason::AppHashMismatch);
            }
        }
    }

    emit(ports.progress, request.operation_id, ProgressPhase::Verifying, stored_size, stored_size);

    let plaintext = match request.range {
        Some(range) => ports.crypto.decode_range(
            &request.profile,
            request.key,
            &stored,
            range.start,
            range.max_len,
        ),
        None => ports.crypto.decode(&request.profile, request.key, &stored),
    };
    let plaintext = match plaintext {
        Ok(plaintext) => plaintext,
        Err(error) => {
            let reason = flag_for(&error);
            return flag_outcome(&mut journal, &ports, &request, reason);
        }
    };

    journal.apply(DownloadEvent::Verified, now(ports.clock)?)?;
    save(ports.journal, &journal)?;
    journal.apply(DownloadEvent::Finish, now(ports.clock)?)?;
    save(ports.journal, &journal)?;
    emit(ports.progress, request.operation_id, ProgressPhase::Done, stored_size, stored_size);
    Ok(DownloadOutcome {
        file_id: request.file_id,
        plaintext,
        parts: request.parts.to_vec(),
        flagged: None,
    })
}
