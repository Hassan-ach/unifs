use provider_api::{validate_chunk_size, ByteRange, CancelFlag};
use support::{Clock, RetryPolicy, Rng};
use types::{AppHash, ErrorKind, FileId, PartRecord, Timestamp};

use crate::error::Error;
use crate::event::{
    FlagReason, FlagSink, ProgressEvent, ProgressPhase, ProgressSink, RetryControl,
};
use crate::ids::OperationId;
use crate::journal::{DownloadEvent, DownloadJournal, JournalRecord, JournalStore};
use crate::transform::{CryptoTransform, HasherFactory, ObjectProfile};
use crate::verify::{validate_part_records, verify_part_metadata};

mod retry;
mod window;

use retry::{next_chunk_with_retry, open_with_retry, stat_with_retry};
use window::{download_window, fetch_header_prefix};

pub struct DownloadRequest<'a> {
    pub operation_id: OperationId,
    pub file_id: FileId,
    pub profile: ObjectProfile,
    pub key: Option<&'a crypto::SecretKey>,
    pub parts: &'a [PartRecord],
    pub range: Option<ByteRange>,
    pub chunk_size: u64,
    pub retry_policy: RetryPolicy,
    pub cancel: &'a CancelFlag,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadSummary {
    pub file_id: FileId,
    pub plaintext_len: u64,
    pub parts: Vec<PartRecord>,
    pub flagged: Option<FlagReason>,
}

pub trait PlaintextSink {
    fn write(&mut self, bytes: &[u8]) -> Result<(), Error>;
}

pub struct VecSink {
    bytes: Vec<u8>,
}

impl VecSink {
    #[must_use]
    pub fn new() -> Self {
        Self { bytes: Vec::new() }
    }

    #[must_use]
    pub fn into_inner(self) -> Vec<u8> {
        self.bytes
    }
}

impl Default for VecSink {
    fn default() -> Self {
        Self::new()
    }
}

impl PlaintextSink for VecSink {
    fn write(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }
}

pub(super) fn now(clock: &dyn Clock) -> Result<Timestamp, Error> {
    Ok(clock.now()?)
}

pub(super) fn save(store: &dyn JournalStore, journal: &DownloadJournal) -> Result<(), Error> {
    store.save(&JournalRecord::Download(journal.clone()))
}

pub(super) fn emit(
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

pub(super) fn flag_for(error: &Error) -> FlagReason {
    match error {
        Error::ProviderSizeMismatch { .. } => FlagReason::ProviderSizeMismatch,
        Error::ChecksumMismatch => FlagReason::ChecksumMismatch,
        Error::MetadataMismatch => FlagReason::MetadataMismatch,
        Error::AppHashMismatch => FlagReason::AppHashMismatch,
        Error::DownloadShort { .. } => FlagReason::DownloadShort,
        _ => FlagReason::DecodeFailed,
    }
}

pub(super) fn flag_outcome(
    journal: &mut DownloadJournal,
    ports: &DownloadPorts<'_>,
    request: &DownloadRequest<'_>,
    reason: FlagReason,
) -> Result<DownloadSummary, Error> {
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
    Ok(DownloadSummary {
        file_id: request.file_id,
        plaintext_len: 0,
        parts: request.parts.to_vec(),
        flagged: Some(reason),
    })
}

pub async fn download(
    request: DownloadRequest<'_>,
    ports: DownloadPorts<'_>,
    providers: &crate::ports::Providers<'_>,
) -> Result<DownloadOutcome, Error> {
    let mut sink = VecSink::new();
    let summary = download_to(request, &mut sink, ports, providers).await?;
    let plaintext = if summary.flagged.is_some() { Vec::new() } else { sink.into_inner() };
    Ok(DownloadOutcome {
        file_id: summary.file_id,
        plaintext,
        parts: summary.parts,
        flagged: summary.flagged,
    })
}

pub async fn download_to(
    request: DownloadRequest<'_>,
    sink: &mut dyn PlaintextSink,
    mut ports: DownloadPorts<'_>,
    providers: &crate::ports::Providers<'_>,
) -> Result<DownloadSummary, Error> {
    crate::error::check_cancel(request.cancel)?;
    let stored_size = request
        .parts
        .iter()
        .try_fold(0u64, |total, part| total.checked_add(part.byte_length))
        .ok_or(Error::InvalidLayout)?;
    validate_part_records(request.parts, stored_size)?;
    validate_chunk_size(request.chunk_size)?;
    let range = match request.range {
        Some(range) => {
            let end = range.start.checked_add(range.max_len).ok_or(Error::InvalidLayout)?;
            if range.max_len == 0 || end > request.profile.plaintext_size {
                return Err(Error::InvalidLayout);
            }
            Some((range.start, range.max_len))
        }
        None => None,
    };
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
        crate::error::check_cancel(request.cancel)?;
        let provider = providers.get(&part.account_id)?;
        let info = match stat_with_retry(
            provider,
            part,
            &request.retry_policy,
            ports.rng,
            ports.retry,
            request.cancel,
        )
        .await
        {
            Ok(info) => info,
            Err(error) if error.stable_kind() == ErrorKind::NotFound => {
                return flag_outcome(&mut journal, &ports, &request, FlagReason::ObjectMissing);
            }
            Err(error) => return Err(error),
        };
        if let Err(error) = verify_part_metadata(part, &info) {
            let reason = flag_for(&error);
            return flag_outcome(&mut journal, &ports, &request, reason);
        }
    }

    journal.apply(DownloadEvent::PartsChecked, now(ports.clock)?)?;
    save(ports.journal, &journal)?;
    if let Some((start, length)) = range {
        let header_prefix = fetch_header_prefix(&request, &mut ports, providers).await?;
        let (stored_start, stored_length) =
            ports.crypto.stored_range(&request.profile, &header_prefix, start, length)?;
        return download_window(
            &request,
            &mut ports,
            providers,
            sink,
            &mut journal,
            stored_size,
            (start, length, stored_start, stored_length),
            &header_prefix,
        )
        .await;
    }
    journal.apply(DownloadEvent::StreamStarted, now(ports.clock)?)?;
    save(ports.journal, &journal)?;
    emit(ports.progress, request.operation_id, ProgressPhase::Downloading, 0, stored_size);

    let mut decoder = match ports.crypto.decoder(&request.profile, request.key) {
        Ok(decoder) => Some(decoder),
        Err(error) => {
            let reason = flag_for(&error);
            return flag_outcome(&mut journal, &ports, &request, reason);
        }
    };
    let mut written = 0u64;
    let mut completed = 0u64;
    for part in request.parts {
        crate::error::check_cancel(request.cancel)?;
        let provider = providers.get(&part.account_id)?;
        let mut body = open_with_retry(
            provider,
            part,
            None,
            &request.retry_policy,
            ports.rng,
            ports.retry,
            request.cancel,
        )
        .await?;
        let mut hasher = ports.hasher.hasher();
        let mut part_completed = 0u64;
        loop {
            let Some(chunk) = next_chunk_with_retry(
                body.as_mut(),
                request.chunk_size,
                &request.retry_policy,
                ports.rng,
                ports.retry,
                request.cancel,
            )
            .await?
            else {
                break;
            };
            hasher.update(&chunk);
            part_completed =
                part_completed.saturating_add(u64::try_from(chunk.len()).unwrap_or(u64::MAX));
            completed = completed.saturating_add(u64::try_from(chunk.len()).unwrap_or(u64::MAX));
            let decoded = match decoder.as_mut().ok_or(Error::InvalidLayout)?.push(&chunk) {
                Ok(decoded) => decoded,
                Err(error) => {
                    let reason = flag_for(&error);
                    return flag_outcome(&mut journal, &ports, &request, reason);
                }
            };
            sink.write(&decoded)?;
            written = written.saturating_add(u64::try_from(decoded.len()).unwrap_or(u64::MAX));
            emit(
                ports.progress,
                request.operation_id,
                ProgressPhase::Downloading,
                completed.min(stored_size),
                stored_size,
            );
        }
        if part_completed != part.byte_length {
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

    let plaintext = match decoder.take() {
        Some(mut decoder) => decoder.finish(),
        None => Err(Error::InvalidLayout),
    };
    let plaintext = match plaintext {
        Ok(plaintext) => plaintext,
        Err(error) => {
            let reason = flag_for(&error);
            return flag_outcome(&mut journal, &ports, &request, reason);
        }
    };
    sink.write(&plaintext)?;
    written = written.saturating_add(u64::try_from(plaintext.len()).unwrap_or(u64::MAX));

    journal.apply(DownloadEvent::Verified, now(ports.clock)?)?;
    save(ports.journal, &journal)?;
    journal.apply(DownloadEvent::Finish, now(ports.clock)?)?;
    save(ports.journal, &journal)?;
    emit(ports.progress, request.operation_id, ProgressPhase::Done, stored_size, stored_size);
    Ok(DownloadSummary {
        file_id: request.file_id,
        plaintext_len: written,
        parts: request.parts.to_vec(),
        flagged: None,
    })
}
