use std::collections::VecDeque;

use unifs_provider_api::{
    piece_accepted, CancelFlag, LocationKind, MimeType, ObjectInfo, ProviderObjectId,
    StorageProvider, UploadToken,
};
use unifs_support::{Clock, RetryPolicy, Rng};
use unifs_types::{AppHash, FileId, ProviderHash, Timestamp};

use crate::error::Error;
use crate::event::{FlagReason, ProgressEvent, ProgressPhase, ProgressSink, RetryControl};
use crate::ids::{random_object_name, OperationId};
use crate::journal::{
    JournalRecord, JournalStore, UploadEvent, UploadJournal, UploadPartJournal, UploadState,
};
use crate::placement::{plan_placement, AccountSpace, PartPlan};
use crate::ports::{plan_retry, CommitSink, CommittedPart, Providers, StorageChange};
use crate::reservation::{release_plan, reserve_plan, ReservationStore};
use crate::transform::{
    hash_bytes, CryptoTransform, HasherFactory, ObjectEncoder, ObjectProfile, StoredHasher,
};
use crate::verify::{md5_hash, verify_uploaded_part, Md5Hasher};

pub struct UploadRequest<'a> {
    pub operation_id: OperationId,
    pub file_id: FileId,
    pub profile: ObjectProfile,
    pub key: Option<&'a unifs_crypto::SecretKey>,
    pub plaintext: &'a [u8],
    pub mime: &'a MimeType,
    pub accounts: Vec<AccountSpace>,
    pub piece_size: u32,
    pub retry_policy: RetryPolicy,
}

pub struct StreamingUploadRequest<'a> {
    pub operation_id: OperationId,
    pub file_id: FileId,
    pub profile: ObjectProfile,
    pub key: Option<&'a unifs_crypto::SecretKey>,
    pub mime: &'a MimeType,
    pub accounts: Vec<AccountSpace>,
    pub piece_size: u32,
    pub retry_policy: RetryPolicy,
}

pub trait PlaintextSource {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, Error>;
}

pub struct SliceSource<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> SliceSource<'a> {
    #[must_use]
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }
}

impl PlaintextSource for SliceSource<'_> {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, Error> {
        let remaining = self.bytes.get(self.position..).ok_or(Error::InvalidLayout)?;
        let length = remaining.len().min(out.len());
        let source = remaining.get(..length).ok_or(Error::InvalidLayout)?;
        let destination = out.get_mut(..length).ok_or(Error::InvalidLayout)?;
        destination.copy_from_slice(source);
        self.position += length;
        Ok(length)
    }
}

trait StoredFeed {
    fn fill(&mut self, length: u64, buffer: &mut Vec<u8>) -> Result<(), Error>;

    fn skip(&mut self, length: u64) -> Result<(), Error>;

    fn drain(&mut self) -> Result<(), Error>;
}

struct EncodedFeed<'a> {
    source: &'a mut dyn PlaintextSource,
    encoder: Box<dyn ObjectEncoder>,
    pending: VecDeque<u8>,
    finished: bool,
    read_size: usize,
}

impl<'a> EncodedFeed<'a> {
    fn new(
        source: &'a mut dyn PlaintextSource,
        encoder: Box<dyn ObjectEncoder>,
        read_size: usize,
    ) -> Self {
        Self {
            source,
            encoder,
            pending: VecDeque::new(),
            finished: false,
            read_size: read_size.max(1),
        }
    }

    fn read_more(&mut self) -> Result<(), Error> {
        if self.finished {
            return Ok(());
        }
        let mut scratch = vec![0u8; self.read_size];
        let read = self.source.read(&mut scratch)?;
        if read == 0 {
            self.finished = true;
            let tail = self.encoder.finish()?;
            self.pending.extend(tail);
        } else {
            let chunk = scratch.get(..read).ok_or(Error::InvalidLayout)?;
            let encoded = self.encoder.push(chunk)?;
            self.pending.extend(encoded);
        }
        Ok(())
    }
}

impl StoredFeed for EncodedFeed<'_> {
    fn fill(&mut self, length: u64, buffer: &mut Vec<u8>) -> Result<(), Error> {
        buffer.clear();
        let target = usize::try_from(length).map_err(|_| Error::InvalidLayout)?;
        while buffer.len() < target {
            if self.pending.is_empty() {
                self.read_more()?;
                if self.pending.is_empty() && self.finished {
                    return Err(Error::InvalidLayout);
                }
            }
            let needed = target - buffer.len();
            let take = needed.min(self.pending.len());
            buffer.extend(self.pending.drain(..take));
        }
        Ok(())
    }

    fn skip(&mut self, length: u64) -> Result<(), Error> {
        let mut discarded = Vec::new();
        let mut remaining = length;
        while remaining > 0 {
            let step = remaining.min(u64::try_from(self.read_size).unwrap_or(u64::MAX));
            self.fill(step, &mut discarded)?;
            remaining -= step;
        }
        Ok(())
    }

    fn drain(&mut self) -> Result<(), Error> {
        while !self.finished {
            self.read_more()?;
        }
        if self.pending.is_empty() {
            Ok(())
        } else {
            Err(Error::InvalidLayout)
        }
    }
}

struct SliceFeed<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> SliceFeed<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }
}

impl StoredFeed for SliceFeed<'_> {
    fn fill(&mut self, length: u64, buffer: &mut Vec<u8>) -> Result<(), Error> {
        buffer.clear();
        let length = usize::try_from(length).map_err(|_| Error::InvalidLayout)?;
        let end = self.position.checked_add(length).ok_or(Error::InvalidLayout)?;
        let slice = self.bytes.get(self.position..end).ok_or(Error::InvalidLayout)?;
        buffer.extend_from_slice(slice);
        self.position = end;
        Ok(())
    }

    fn skip(&mut self, length: u64) -> Result<(), Error> {
        let length = usize::try_from(length).map_err(|_| Error::InvalidLayout)?;
        let end = self.position.checked_add(length).ok_or(Error::InvalidLayout)?;
        if end > self.bytes.len() {
            return Err(Error::InvalidLayout);
        }
        self.position = end;
        Ok(())
    }

    fn drain(&mut self) -> Result<(), Error> {
        Ok(())
    }
}

pub struct UploadPorts<'a> {
    pub journal: &'a dyn JournalStore,
    pub reservations: &'a dyn ReservationStore,
    pub clock: &'a dyn Clock,
    pub rng: &'a mut dyn Rng,
    pub hasher: &'a dyn HasherFactory,
    pub crypto: &'a dyn CryptoTransform,
    pub commit: &'a dyn CommitSink,
    pub progress: &'a dyn ProgressSink,
    pub retry: &'a dyn RetryControl,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadOutcome {
    pub file_id: FileId,
    pub stored_size: u64,
    pub app_hash: AppHash,
    pub parts: Vec<CommittedPart>,
    pub journal: UploadJournal,
}

pub struct FinishedPart {
    pub info: ObjectInfo,
    pub provider_hash: Option<ProviderHash>,
    pub app_hash: AppHash,
}

fn now(clock: &dyn Clock) -> Result<Timestamp, Error> {
    Ok(clock.now()?)
}

fn save(store: &dyn JournalStore, journal: &UploadJournal) -> Result<(), Error> {
    store.save(&JournalRecord::Upload(journal.clone()))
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

fn aligned_piece_size(piece_size: u32, alignment: u64) -> Result<u64, Error> {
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

async fn ensure_data_location(
    provider: &dyn StorageProvider,
    policy: &RetryPolicy,
    rng: &mut dyn Rng,
    retry: &dyn RetryControl,
) -> Result<ProviderObjectId, Error> {
    let mut attempt = 0u32;
    loop {
        match provider.ensure_location(LocationKind::Data).await {
            Ok(location) => return Ok(location),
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

#[allow(clippy::too_many_arguments)]
async fn stream_pieces(
    session: &mut dyn unifs_provider_api::UploadSession,
    part: &PartPlan,
    feed: &mut dyn StoredFeed,
    initial_offset: u64,
    alignment: u64,
    piece_size: u32,
    policy: &RetryPolicy,
    rng: &mut dyn Rng,
    retry: &dyn RetryControl,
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
    let cancel = CancelFlag::new();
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
        match session.send_piece(offset, piece, &cancel).await {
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
                let wrapped = Error::Provider(error);
                if plan_retry(&wrapped, attempt, policy, rng, retry)? {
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

async fn rollback_upload(
    journal: &mut UploadJournal,
    ports: &UploadPorts<'_>,
    providers: &Providers<'_>,
) {
    for part in &journal.parts {
        if let Some(object_id) = &part.provider_object_id {
            if let Ok(provider) = providers.get(&part.plan.account_id) {
                let _ = provider.delete_object(object_id).await;
            }
        }
    }
    let _ = release_plan(ports.reservations, &journal.operation_id);
    let _ = journal.apply(UploadEvent::Rollback, Timestamp { unix_ms: journal.updated_at.unix_ms });
    let _ = save(ports.journal, journal);
}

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
    };
    upload_stream(streaming, &mut source, ports, providers).await
}

pub async fn upload_stream(
    request: StreamingUploadRequest<'_>,
    source: &mut dyn PlaintextSource,
    ports: UploadPorts<'_>,
    providers: &Providers<'_>,
) -> Result<UploadOutcome, Error> {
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
            let provider = providers.get(&part.account_id)?;
            let capabilities = provider.capabilities()?;
            let location =
                ensure_data_location(provider, &request.retry_policy, ports.rng, ports.retry)
                    .await?;
            let names = random_object_name(ports.rng)?;
            let mut attempt = 0u32;
            let mut session = loop {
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
                        )? {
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
            let info = session.finish().await?;
            let expected_md5 = part_md5.finish();
            verify_uploaded_part(part.byte_length, &expected_md5, &info)?;
            let provider_object_id = ProviderObjectId::parse_bytes(&info.provider_object_id)
                .map_err(|_| Error::InvalidLayout)?;
            let part_hash = part_hasher.finish();
            let committed_part = CommittedPart {
                part_index: part.part_index,
                byte_offset: part.byte_offset,
                byte_length: part.byte_length,
                account_id: part.account_id,
                provider_object_id: provider_object_id.clone(),
                cloud_object_name: names.cloud,
                provider_hash: info.checksum.clone(),
                app_hash: part_hash.clone(),
                provider_modified_at: info.modified_at.clone(),
                status: unifs_types::PartStatus::Verified,
            };
            journal.apply(
                UploadEvent::PartFinished {
                    part_index: part.part_index.0,
                    provider_object_id,
                    provider_hash: info.checksum,
                    provider_modified_at: info.modified_at,
                    app_hash: part_hash,
                },
                now(ports.clock)?,
            )?;
            save(ports.journal, &journal)?;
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
                rollback_upload(&mut journal, &ports, providers).await;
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
    journal: &mut UploadJournal,
    journal_store: &dyn JournalStore,
    progress: &dyn ProgressSink,
    operation_id: OperationId,
    total: u64,
    clock: &dyn Clock,
    hasher: &dyn HasherFactory,
) -> Result<FinishedPart, Error> {
    let capabilities = provider.capabilities()?;
    let mut attempt = 0u32;
    let mut session = loop {
        match provider.resume_upload(token).await {
            Ok(session) => break session,
            Err(error) => {
                let wrapped = Error::Provider(error);
                if plan_retry(&wrapped, attempt, policy, rng, retry)? {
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
    let info = session.finish().await?;
    let expected_md5 = md5_hash(part_bytes);
    verify_uploaded_part(part.byte_length, &expected_md5, &info)?;
    let app_hash = hash_bytes(hasher, part_bytes);
    Ok(FinishedPart { provider_hash: info.checksum.clone(), info, app_hash })
}

pub fn flag_reason_for_error(error: &Error) -> FlagReason {
    match error {
        Error::ProviderSizeMismatch { .. } => FlagReason::ProviderSizeMismatch,
        Error::ChecksumMismatch | Error::MetadataMismatch => FlagReason::MetadataMismatch,
        Error::AppHashMismatch => FlagReason::AppHashMismatch,
        Error::DownloadShort { .. } => FlagReason::DownloadShort,
        Error::Crypto(_) => FlagReason::DecodeFailed,
        _ => FlagReason::DecodeFailed,
    }
}

pub fn begin_vault_commit(
    journal: &mut UploadJournal,
    record: String,
    store: &dyn JournalStore,
    now: Timestamp,
) -> Result<(), Error> {
    if journal.state == UploadState::PartsVerified {
        journal.apply(UploadEvent::VaultCommitStarted { record }, now)?;
        save(store, journal)?;
    }
    Ok(())
}

pub fn finish_upload(
    journal: &mut UploadJournal,
    store: &dyn JournalStore,
    reservations: &dyn ReservationStore,
    now: Timestamp,
) -> Result<(), Error> {
    if journal.state == UploadState::VaultCommitInFlight {
        journal.apply(UploadEvent::VaultCommitted, now)?;
        save(store, journal)?;
        release_plan(reservations, &journal.operation_id)?;
        journal.apply(UploadEvent::Finish, now)?;
        save(store, journal)?;
    }
    Ok(())
}

pub fn abort_upload(
    journal: &mut UploadJournal,
    store: &dyn JournalStore,
    reservations: &dyn ReservationStore,
    now: Timestamp,
) -> Result<(), Error> {
    if matches!(
        journal.state,
        UploadState::Planned
            | UploadState::Reserved
            | UploadState::Uploading
            | UploadState::PartsVerified
            | UploadState::VaultCommitInFlight
    ) {
        journal.apply(UploadEvent::Rollback, now)?;
        save(store, journal)?;
        release_plan(reservations, &journal.operation_id)?;
    }
    Ok(())
}

pub fn remaining_upload_parts(journal: &UploadJournal) -> Vec<&UploadPartJournal> {
    journal.parts.iter().filter(|part| part.provider_object_id.is_none()).collect()
}
