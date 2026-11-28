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

async fn next_chunk_with_retry(
    body: &mut dyn unifs_provider_api::DownloadBody,
    chunk_size: u64,
    policy: &RetryPolicy,
    rng: &mut dyn Rng,
    retry: &dyn RetryControl,
) -> Result<Option<Vec<u8>>, Error> {
    let cancel = CancelFlag::new();
    let mut attempt = 0u32;
    loop {
        match body.read_chunk(chunk_size, &cancel).await {
            Ok(chunk) if chunk.is_empty() => return Ok(None),
            Ok(chunk) => return Ok(Some(chunk)),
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
    let stored_size = request
        .parts
        .iter()
        .try_fold(0u64, |total, part| total.checked_add(part.byte_length))
        .ok_or(Error::InvalidLayout)?;
    validate_part_records(request.parts, stored_size)?;
    validate_chunk_size(request.chunk_size)?;
    let window = match request.range {
        Some(range) => {
            let end = range.start.checked_add(range.max_len).ok_or(Error::InvalidLayout)?;
            if range.max_len == 0 || end > request.profile.plaintext_size {
                return Err(Error::InvalidLayout);
            }
            let (stored_start, stored_length) =
                ports.crypto.stored_range(&request.profile, range.start, range.max_len)?;
            Some((range.start, range.max_len, stored_start, stored_length))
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
    if let Some(window) = window {
        return download_window(
            &request,
            &mut ports,
            providers,
            sink,
            &mut journal,
            stored_size,
            window,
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
        let provider = providers.get(&part.account_id)?;
        let mut body =
            open_with_retry(provider, part, None, &request.retry_policy, ports.rng, ports.retry)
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

async fn download_window(
    request: &DownloadRequest<'_>,
    ports: &mut DownloadPorts<'_>,
    providers: &crate::ports::Providers<'_>,
    sink: &mut dyn PlaintextSink,
    journal: &mut DownloadJournal,
    stored_size: u64,
    window: (u64, u64, u64, u64),
) -> Result<DownloadSummary, Error> {
    let (start, length, stored_start, stored_length) = window;
    journal.apply(DownloadEvent::StreamStarted, now(ports.clock)?)?;
    save(ports.journal, journal)?;
    emit(ports.progress, request.operation_id, ProgressPhase::Downloading, 0, stored_length);
    let header_prefix = if request.profile.encryption_mode == unifs_types::EncryptionMode::Encrypted
    {
        let header_len =
            u64::try_from(unifs_crypto::CONTAINER_HEADER_LEN).map_err(|_| Error::InvalidLayout)?;
        fetch_stored_window(request, ports, providers, 0, header_len).await?
    } else {
        Vec::new()
    };
    let stored =
        fetch_stored_window(request, ports, providers, stored_start, stored_length).await?;
    emit(
        ports.progress,
        request.operation_id,
        ProgressPhase::Downloading,
        stored_length,
        stored_length,
    );
    emit(ports.progress, request.operation_id, ProgressPhase::Verifying, stored_size, stored_size);
    let plaintext = match ports.crypto.decode_range(
        &request.profile,
        request.key,
        crate::transform::StoredRange {
            header_prefix: &header_prefix,
            stored_start,
            stored: &stored,
            start,
            length,
        },
    ) {
        Ok(plaintext) => plaintext,
        Err(error) => {
            let reason = flag_for(&error);
            return flag_outcome(journal, ports, request, reason);
        }
    };
    sink.write(&plaintext)?;
    journal.apply(DownloadEvent::Verified, now(ports.clock)?)?;
    save(ports.journal, journal)?;
    journal.apply(DownloadEvent::Finish, now(ports.clock)?)?;
    save(ports.journal, journal)?;
    emit(ports.progress, request.operation_id, ProgressPhase::Done, stored_size, stored_size);
    Ok(DownloadSummary {
        file_id: request.file_id,
        plaintext_len: u64::try_from(plaintext.len()).unwrap_or(u64::MAX),
        parts: request.parts.to_vec(),
        flagged: None,
    })
}

async fn fetch_stored_window(
    request: &DownloadRequest<'_>,
    ports: &mut DownloadPorts<'_>,
    providers: &crate::ports::Providers<'_>,
    start: u64,
    length: u64,
) -> Result<Vec<u8>, Error> {
    let plan = plan_download_ranges(request.parts, start, length)?;
    let expected = usize::try_from(length).map_err(|_| Error::InvalidLayout)?;
    let mut out = Vec::with_capacity(expected);
    for range in plan {
        let index = usize::try_from(range.part_index).map_err(|_| Error::InvalidLayout)?;
        let part = request.parts.get(index).ok_or(Error::InvalidLayout)?;
        let provider = providers.get(&part.account_id)?;
        let mut body = open_with_retry(
            provider,
            part,
            Some(range.range),
            &request.retry_policy,
            ports.rng,
            ports.retry,
        )
        .await?;
        let mut read = 0u64;
        while read < range.range.max_len {
            let Some(chunk) = next_chunk_with_retry(
                body.as_mut(),
                request.chunk_size,
                &request.retry_policy,
                ports.rng,
                ports.retry,
            )
            .await?
            else {
                break;
            };
            read = read.saturating_add(u64::try_from(chunk.len()).unwrap_or(u64::MAX));
            out.extend_from_slice(&chunk);
        }
        if read != range.range.max_len {
            return Err(Error::DownloadShort { expected: range.range.max_len, actual: read });
        }
    }
    if out.len() != expected {
        return Err(Error::DownloadShort {
            expected: length,
            actual: u64::try_from(out.len()).unwrap_or(u64::MAX),
        });
    }
    Ok(out)
}
