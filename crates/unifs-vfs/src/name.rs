use unifs_types::{NodeRecordPatch, ValidateShape};

use crate::error::Error;

#[must_use = "validation errors must be handled"]
pub fn validate_node_name(name: &str) -> Result<(), Error> {
    let patch = NodeRecordPatch { name: Some(name.to_owned()), ..NodeRecordPatch::default() };
    patch.validate_shape().map_err(|_| Error::InvalidName)
}
