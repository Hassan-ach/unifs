use unifs_support::Rng;
use unifs_types::RequestId;
use uuid::Uuid;

use crate::error::AppError;

pub(crate) fn new_uuid(rng: &mut impl Rng) -> Result<Uuid, AppError> {
    let mut bytes = [0u8; 16];
    rng.fill_bytes(&mut bytes)?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(Uuid::from_bytes(bytes))
}

pub(crate) fn operation_id(
    request_id: RequestId,
    node_id: unifs_types::NodeId,
    tag: u8,
) -> unifs_storage::OperationId {
    let mut bytes = node_id.wire_bytes();
    let request = request_id.wire_bytes();
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte ^= request.get(index).copied().unwrap_or(0);
    }
    bytes[0] ^= tag;
    unifs_storage::OperationId::from_bytes(bytes)
}

pub(crate) fn derived_request(revision: u64, index: u32) -> RequestId {
    let value = (0xA7u128 << 120) | (u128::from(revision) << 32) | u128::from(index);
    RequestId::from_uuid(Uuid::from_u128(value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use unifs_testkit::build_fixed_rng;

    #[test]
    fn generated_identifiers_are_version_four_uuids() {
        let mut rng = build_fixed_rng(11);
        let id = new_uuid(&mut rng).unwrap();
        assert_eq!(id.get_version_num(), 4);
        assert_eq!(id.get_variant(), uuid::Variant::RFC4122);
    }

    #[test]
    fn derived_request_ids_are_unique_per_revision_and_index() {
        let first = derived_request(3, 0);
        let second = derived_request(3, 1);
        let third = derived_request(4, 0);
        assert_ne!(first, second);
        assert_ne!(second, third);
        assert_ne!(first, third);
    }
}
