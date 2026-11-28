use unifs_types::{ChangeRecordHeader, SnapshotPayload, ValidateShape};

use crate::cbor;
use crate::error::Error;

pub fn encode_snapshot_payload(snapshot: &SnapshotPayload) -> Result<Vec<u8>, Error> {
    snapshot.validate_shape()?;
    cbor::encode_canonical(snapshot)
}

pub fn decode_snapshot_payload(bytes: &[u8]) -> Result<SnapshotPayload, Error> {
    let snapshot: SnapshotPayload = cbor::decode_exact(bytes)?;
    snapshot.validate_shape()?;
    Ok(snapshot)
}

pub fn encode_change_record_payload(record: &ChangeRecordHeader) -> Result<Vec<u8>, Error> {
    record.validate_shape()?;
    cbor::encode_canonical(record)
}

pub fn decode_change_record_payload(bytes: &[u8]) -> Result<ChangeRecordHeader, Error> {
    let record: ChangeRecordHeader = cbor::decode_exact(bytes)?;
    record.validate_shape()?;
    Ok(record)
}
