use unifs_types::{NodeRecordPatch, Timestamp, ValidateShape};

use crate::error::Error;

#[must_use = "validation errors must be handled"]
pub fn validate_node_name(name: &str) -> Result<(), Error> {
    let patch = NodeRecordPatch { name: Some(name.to_owned()), ..NodeRecordPatch::default() };
    patch.validate_shape().map_err(|_| Error::InvalidName)
}

pub(crate) fn validate_created_at(created_at: Timestamp) -> Result<(), Error> {
    created_at.validate_in("vfs", "created_at").map_err(|_| Error::InvalidTimestamp)
}

pub(crate) fn validate_modified_at(
    modified_at: Timestamp,
    created_at: Timestamp,
) -> Result<(), Error> {
    modified_at.validate_in("vfs", "modified_at").map_err(|_| Error::InvalidTimestamp)?;
    if modified_at.unix_ms < created_at.unix_ms {
        return Err(Error::TimestampBeforeCreation);
    }
    Ok(())
}
