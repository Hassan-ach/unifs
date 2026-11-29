use std::collections::HashSet;

use crate::error::Error;
use crate::validate::validate_object_info;
use crate::values::{
    ByteRange, Capabilities, DownloadPlan, ObjectInfo, QuotaState, DOWNLOAD_CHUNK_MAX,
};

#[must_use = "vault quota fields are derived from QuotaState"]
pub fn quota_vault_fields(quota: &QuotaState) -> (Option<u64>, Option<u64>) {
    match quota {
        QuotaState::Finite { total_bytes, used_bytes } => (Some(*total_bytes), Some(*used_bytes)),
        QuotaState::Unlimited { used_bytes } => (None, Some(*used_bytes)),
        QuotaState::Unknown { used_bytes } => (None, *used_bytes),
    }
}

#[must_use = "piece acceptance errors must be handled"]
pub fn piece_accepted(
    alignment: u64,
    total_size: u64,
    offset: u64,
    piece_length: u64,
) -> Result<(), Error> {
    if alignment == 0 {
        return Err(Error::capabilities_alignment());
    }
    if piece_length == 0 {
        return Err(piece_error("empty_piece", alignment, total_size, offset, piece_length));
    }
    let Some(end) = offset.checked_add(piece_length) else {
        return Err(piece_error("overflow", alignment, total_size, offset, piece_length));
    };
    if end > total_size {
        return Err(piece_error("past_end", alignment, total_size, offset, piece_length));
    }
    if end < total_size && !piece_length.is_multiple_of(alignment) {
        return Err(piece_error("misaligned", alignment, total_size, offset, piece_length));
    }
    Ok(())
}

fn piece_error(
    detail: &'static str,
    alignment: u64,
    total_size: u64,
    offset: u64,
    piece_length: u64,
) -> Error {
    Error::piece_rule(detail, alignment, total_size, offset, piece_length)
}

#[must_use = "confirmed-offset errors must be handled"]
pub fn confirmed_offset_accepted(
    alignment: u64,
    total_size: u64,
    offset: u64,
) -> Result<(), Error> {
    if alignment == 0 {
        return Err(Error::capabilities_alignment());
    }
    if offset > total_size {
        return Err(Error::confirmed_offset("past_end", alignment, total_size, offset));
    }
    if offset == total_size {
        return Ok(());
    }
    if !offset.is_multiple_of(alignment) {
        return Err(Error::confirmed_offset("unaligned", alignment, total_size, offset));
    }
    Ok(())
}

#[must_use = "download-plan errors must be handled"]
pub fn download_plan(
    capabilities: &Capabilities,
    object_size: u64,
    range: Option<ByteRange>,
) -> Result<DownloadPlan, Error> {
    let Some(range) = range else {
        return Ok(DownloadPlan::Window { start: 0, max_len: object_size });
    };
    if !capabilities.range_reads {
        return Err(Error::download_range_unsupported());
    }
    if range.max_len == 0 {
        return Err(Error::download_range_empty(range.start));
    }
    if range.start >= object_size {
        return Ok(DownloadPlan::Empty);
    }
    Ok(DownloadPlan::Window { start: range.start, max_len: range.max_len })
}

#[must_use = "chunk-size errors must be handled"]
pub fn validate_chunk_size(supplied: u64) -> Result<(), Error> {
    if supplied == 0 || supplied > DOWNLOAD_CHUNK_MAX {
        Err(Error::download_chunk_size(supplied))
    } else {
        Ok(())
    }
}

#[must_use = "the ordered subsequence is the result"]
pub fn earliest_objects(items: &[ObjectInfo]) -> Vec<ObjectInfo> {
    let Some(first) = items.first() else {
        return Vec::new();
    };
    let mut earliest = &first.created_at;
    for item in items.iter().skip(1) {
        if &item.created_at < earliest {
            earliest = &item.created_at;
        }
    }

    let mut selected: Vec<&ObjectInfo> =
        items.iter().filter(|item| item.created_at.cmp(earliest).is_eq()).collect();
    selected.sort_by(|left, right| name_then_id(left, right));
    selected.into_iter().cloned().collect()
}

#[must_use = "find-result errors must be handled"]
pub fn validate_find_result(items: &[ObjectInfo]) -> Result<Vec<ObjectInfo>, Error> {
    for item in items {
        validate_object_info(item)?;
    }

    let mut seen = HashSet::new();
    for item in items {
        if !seen.insert(item.provider_object_id.as_slice()) {
            return Err(Error::find_duplicate_id());
        }
    }

    let mut previous = items.first();
    for current in items.iter().skip(1) {
        if let Some(previous) = previous {
            if sort_key(previous) >= sort_key(current) {
                return Err(Error::find_unsorted());
            }
        }
        previous = Some(current);
    }
    Ok(items.to_vec())
}

fn sort_key(info: &ObjectInfo) -> (&crate::ProviderTimestamp, &[u8], &[u8]) {
    (&info.created_at, info.name.as_slice(), info.provider_object_id.as_slice())
}

fn name_then_id(left: &ObjectInfo, right: &ObjectInfo) -> std::cmp::Ordering {
    left.name.cmp(&right.name).then_with(|| left.provider_object_id.cmp(&right.provider_object_id))
}
