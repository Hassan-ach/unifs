use types::{CloudObjectName, NodeId, PartIndex, PartRecord, RequestId};

use crate::error::AppError;

const MIGRATION_TAG: u8 = 4;

pub(crate) fn transaction(request_id: RequestId, file_id: NodeId) -> storage::OperationId {
    crate::ids::operation_id(request_id, file_id, MIGRATION_TAG)
}

pub(crate) fn object_name(
    operation: storage::OperationId,
    index: u32,
) -> Result<CloudObjectName, AppError> {
    let mut bytes = *operation.as_bytes();
    let mixed = (u64::from(index)).to_le_bytes();
    for (slot, byte) in bytes.iter_mut().take(8).zip(mixed.iter()) {
        *slot ^= byte;
    }
    Ok(CloudObjectName::from_bytes(bytes))
}

pub(crate) fn merge_parts(
    kept: &[PartRecord],
    migrated: &[PartRecord],
) -> Result<Vec<PartRecord>, AppError> {
    let mut parts: Vec<PartRecord> = kept.to_vec();
    parts.extend_from_slice(migrated);
    parts.sort_by_key(|part| (part.byte_offset, part.account_id));
    for (index, part) in parts.iter_mut().enumerate() {
        part.part_index = PartIndex(u32::try_from(index).map_err(|_| AppError::InvalidErrorCode)?);
    }
    Ok(parts)
}
