use md5::{Digest, Md5};
use unifs_provider_api::{ByteRange, ObjectInfo, ProviderChecksumAlg};
use unifs_types::{PartRecord, ProviderHash};

use crate::error::Error;
use crate::placement::PartPlan;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DownloadRange {
    pub part_index: u32,
    pub range: ByteRange,
}

fn validate_ranges<I>(ranges: I, stored_size: u64) -> Result<(), Error>
where
    I: IntoIterator<Item = (u64, u64)>,
{
    let mut expected_offset = 0u64;
    let mut any = false;
    for (offset, length) in ranges {
        any = true;
        if length == 0 || offset != expected_offset {
            return Err(Error::InvalidLayout);
        }
        expected_offset = expected_offset.checked_add(length).ok_or(Error::InvalidLayout)?;
    }
    if !any {
        if stored_size == 0 {
            return Ok(());
        }
        return Err(Error::InvalidLayout);
    }
    if expected_offset != stored_size {
        return Err(Error::InvalidLayout);
    }
    Ok(())
}

pub fn validate_part_plans(parts: &[PartPlan], stored_size: u64) -> Result<(), Error> {
    validate_ranges(parts.iter().map(|part| (part.byte_offset, part.byte_length)), stored_size)
}

pub fn validate_part_records(parts: &[PartRecord], stored_size: u64) -> Result<(), Error> {
    validate_ranges(parts.iter().map(|part| (part.byte_offset, part.byte_length)), stored_size)
}

pub fn plan_download_ranges(
    parts: &[PartRecord],
    stored_start: u64,
    stored_length: u64,
) -> Result<Vec<DownloadRange>, Error> {
    let stored_end = stored_start.checked_add(stored_length).ok_or(Error::InvalidLayout)?;
    let total = parts
        .iter()
        .try_fold(0u64, |total, part| total.checked_add(part.byte_length))
        .ok_or(Error::InvalidLayout)?;
    if stored_end > total {
        return Err(Error::InvalidLayout);
    }
    if stored_length == 0 {
        return Ok(Vec::new());
    }
    let mut ranges = Vec::new();
    for part in parts {
        let part_start = part.byte_offset;
        let part_end = part_start.checked_add(part.byte_length).ok_or(Error::InvalidLayout)?;
        let overlap_start = part_start.max(stored_start);
        let overlap_end = part_end.min(stored_end);
        if overlap_start < overlap_end {
            let local_start = overlap_start - part_start;
            let length = overlap_end - overlap_start;
            ranges.push(DownloadRange {
                part_index: part.part_index.0,
                range: ByteRange { start: local_start, max_len: length },
            });
        }
    }
    Ok(ranges)
}

pub struct Md5Hasher {
    inner: Md5,
}

impl Md5Hasher {
    #[must_use]
    pub fn new() -> Self {
        Self { inner: Md5::new() }
    }

    pub fn update(&mut self, bytes: &[u8]) {
        self.inner.update(bytes);
    }

    #[must_use]
    pub fn finish(self) -> ProviderHash {
        ProviderHash { algorithm: ProviderChecksumAlg::Md5, digest: self.inner.finalize().to_vec() }
    }
}

impl Default for Md5Hasher {
    fn default() -> Self {
        Self::new()
    }
}

pub fn md5_hash(bytes: &[u8]) -> ProviderHash {
    let mut hasher = Md5Hasher::new();
    hasher.update(bytes);
    hasher.finish()
}

pub fn verify_uploaded_part(
    expected_length: u64,
    expected_md5: &ProviderHash,
    info: &ObjectInfo,
) -> Result<(), Error> {
    if info.size != expected_length {
        return Err(Error::ProviderSizeMismatch { expected: expected_length, actual: info.size });
    }
    if let Some(checksum) = &info.checksum {
        if checksum != expected_md5 {
            return Err(Error::ChecksumMismatch);
        }
    }
    Ok(())
}

pub fn verify_part_metadata(record: &PartRecord, info: &ObjectInfo) -> Result<(), Error> {
    if info.size != record.byte_length {
        return Err(Error::ProviderSizeMismatch {
            expected: record.byte_length,
            actual: info.size,
        });
    }
    if let Some(recorded) = &record.provider_hash {
        match &info.checksum {
            Some(reported) if reported == recorded => {}
            _ => return Err(Error::ChecksumMismatch),
        }
    }
    if info.modified_at != record.provider_modified_at {
        return Err(Error::MetadataMismatch);
    }
    Ok(())
}
