use unifs_types::{DeviceId, PendingVaultOpKind};
use unifs_vault::VaultState;

use crate::error::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RotationPhase {
    Idle,
    OpenBySelf,
    OpenByOther,
}

pub fn rotation_guard(
    state: &VaultState,
    device_id: DeviceId,
    local_uncommitted: bool,
) -> Result<(), Error> {
    if local_uncommitted {
        return Err(Error::rotation_local_pending());
    }
    if state.pending_ops().values().any(|pending| pending.started_by_device != device_id) {
        return Err(Error::rotation_other_device_pending());
    }
    Ok(())
}

#[must_use]
pub fn rotation_phase(state: &VaultState, device_id: DeviceId) -> RotationPhase {
    if state.open_rotation().is_none() {
        return RotationPhase::Idle;
    }
    let started_by_self = state.pending_ops().values().any(|pending| {
        pending.kind == PendingVaultOpKind::VaultKeyRotation
            && pending.started_by_device == device_id
    });
    if started_by_self {
        RotationPhase::OpenBySelf
    } else {
        RotationPhase::OpenByOther
    }
}

#[must_use]
pub fn rotation_pause_required(state: &VaultState, device_id: DeviceId) -> bool {
    rotation_phase(state, device_id) == RotationPhase::OpenByOther
}
