use unifs_support::{Clock, Rng};
use unifs_types::{ChangeRecordHeader, DeviceId, VaultOp, VaultRevision};
use unifs_vault::{ChangeRecordName, VaultState};

use crate::error::Error;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitIntent {
    pub name: ChangeRecordName,
    pub record: ChangeRecordHeader,
}

pub fn prepare_change_record(
    state: &VaultState,
    device_id: DeviceId,
    operations: Vec<VaultOp>,
    clock: &dyn Clock,
    rng: &mut dyn Rng,
) -> Result<CommitIntent, Error> {
    if operations.is_empty() {
        return Err(Error::commit_empty());
    }
    let next = state
        .revision()
        .0
        .checked_add(1)
        .map(VaultRevision)
        .ok_or_else(Error::revision_overflow)?;
    let created_at = clock.now()?;
    let name = ChangeRecordName::new(next, &mut RngRef(rng))?;
    let record = ChangeRecordHeader {
        vault_id: state.vault_id(),
        revision: next,
        base_revision: state.revision(),
        device_id,
        created_at,
        operations,
    };
    Ok(CommitIntent { name, record })
}

struct RngRef<'a>(&'a mut dyn Rng);

impl Rng for RngRef<'_> {
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), unifs_support::Error> {
        self.0.fill_bytes(dest)
    }
}
