use crate::error::Error;
use crate::event::ProgressPhase;
use crate::journal::{DownloadEvent, DownloadJournal};
use crate::verify::plan_download_ranges;

use super::retry::{next_chunk_with_retry, open_with_retry};
use super::{
    emit, flag_for, flag_outcome, now, save, DownloadPorts, DownloadRequest, DownloadSummary,
    PlaintextSink,
};

pub(super) async fn fetch_header_prefix(
    request: &DownloadRequest<'_>,
    ports: &mut DownloadPorts<'_>,
    providers: &crate::ports::Providers<'_>,
) -> Result<Vec<u8>, Error> {
    if request.profile.encryption_mode != types::EncryptionMode::Encrypted {
        return Ok(Vec::new());
    }
    let header_len =
        u64::try_from(crypto::CONTAINER_HEADER_LEN).map_err(|_| Error::InvalidLayout)?;
    fetch_stored_window(request, ports, providers, 0, header_len).await
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn download_window(
    request: &DownloadRequest<'_>,
    ports: &mut DownloadPorts<'_>,
    providers: &crate::ports::Providers<'_>,
    sink: &mut dyn PlaintextSink,
    journal: &mut DownloadJournal,
    stored_size: u64,
    window: (u64, u64, u64, u64),
    header_prefix: &[u8],
) -> Result<DownloadSummary, Error> {
    let (start, length, stored_start, stored_length) = window;
    journal.apply(DownloadEvent::StreamStarted, now(ports.clock)?)?;
    save(ports.journal, journal)?;
    emit(ports.progress, request.operation_id, ProgressPhase::Downloading, 0, stored_length);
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
            header_prefix,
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

pub(super) async fn fetch_stored_window(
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
        crate::error::check_cancel(request.cancel)?;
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
            request.cancel,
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
                request.cancel,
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
