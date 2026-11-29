use std::collections::BTreeSet;

use crate::names::VaultObjectName;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MirrorPlan {
    copy: Vec<VaultObjectName>,
    delete: Vec<VaultObjectName>,
}

impl MirrorPlan {
    #[must_use]
    pub fn copy(&self) -> &[VaultObjectName] {
        &self.copy
    }

    #[must_use]
    pub fn delete(&self) -> &[VaultObjectName] {
        &self.delete
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.copy.is_empty() && self.delete.is_empty()
    }
}

#[must_use]
pub fn plan_mirror(master: &[VaultObjectName], backup: &[VaultObjectName]) -> MirrorPlan {
    let master_set: BTreeSet<VaultObjectName> = master.iter().copied().collect();
    let backup_set: BTreeSet<VaultObjectName> = backup.iter().copied().collect();
    MirrorPlan {
        copy: master_set.difference(&backup_set).copied().collect(),
        delete: backup_set.difference(&master_set).copied().collect(),
    }
}
