//! Pure provider rules shared by implementations (specs/unifs-provider-api.md §6).

use crate::error::Error;
use crate::values::QuotaState;

/// Maps quota state to the optional account-record fields (spec §6.8).
#[must_use = "vault quota fields are derived from QuotaState"]
pub fn quota_vault_fields(quota: &QuotaState) -> (Option<u64>, Option<u64>) {
    match quota {
        QuotaState::Finite { total_bytes, used_bytes } => (Some(*total_bytes), Some(*used_bytes)),
        QuotaState::Unlimited { used_bytes } => (None, Some(*used_bytes)),
        QuotaState::Unknown { used_bytes } => (None, *used_bytes),
    }
}

/// Applies the ordered piece checks of spec §6.1.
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

/// Applies the ordered confirmed-offset checks of spec §6.2.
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
