//! Change record header aggregate (specs/unifs-types.md §5.11).

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::id::{DeviceId, VaultId};
use crate::scalar::VaultRevision;
use crate::time::Timestamp;
use crate::validate::ValidateShape;
use crate::vault_op::VaultOp;

/// Header of one vault change record (spec §5.11).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeRecordHeader {
    pub vault_id: VaultId,
    pub revision: VaultRevision,
    pub base_revision: VaultRevision,
    pub device_id: DeviceId,
    pub created_at: Timestamp,
    pub operations: Vec<VaultOp>,
}

impl ValidateShape for ChangeRecordHeader {
    fn validate_shape(&self) -> Result<(), Error> {
        self.created_at.validate_in("change_record", "created_at")?;
        if self.base_revision.0 >= self.revision.0 {
            return Err(Error::validate("change_record", "base_revision"));
        }
        if self.operations.is_empty() {
            return Err(Error::validate("change_record", "operations"));
        }
        for op in &self.operations {
            op.validate_shape()?;
        }
        Ok(())
    }
}
