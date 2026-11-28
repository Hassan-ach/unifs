use unifs_crypto::{ContainerHeader, KeyPurpose};
use unifs_protocol::{GlobalEvent, SyncStateChanged};
use unifs_sync::{
    plan_poll, rotation_phase, PollAction, PollInput, PollState, RotationObservation, RotationPhase,
};
use unifs_types::{Timestamp, VaultRevision};

use crate::commit::{apply_record, decode_limits, load_store, update_sync_state};
use crate::error::AppError;
use crate::state::CoreState;

fn emit(state: &CoreState, sync: unifs_protocol::SyncState, revision: Option<VaultRevision>) {
    let _ = state.global.try_broadcast(GlobalEvent::SyncStateChanged(SyncStateChanged {
        state: sync,
        last_synced_revision: revision,
        pending_local_changes: state.operations.running_mutations(),
    }));
}

fn observation(state: &CoreState) -> Result<RotationObservation, AppError> {
    let session = state.session.as_ref().ok_or(AppError::VaultLocked)?;
    let phase = rotation_phase(&session.state, state.device_id);
    if state.sync_paused {
        return Ok(if phase == RotationPhase::Idle {
            RotationObservation::Finished
        } else {
            RotationObservation::None
        });
    }
    Ok(match phase {
        RotationPhase::Idle => RotationObservation::None,
        RotationPhase::OpenBySelf => RotationObservation::StartedBySelf,
        RotationPhase::OpenByOther => RotationObservation::StartedByOther,
    })
}

fn needs_snapshot_rebuild(
    applied: VaultRevision,
    newest_snapshot: Option<VaultRevision>,
    next_present: bool,
) -> bool {
    !next_present && newest_snapshot.is_some_and(|revision| revision.0 > applied.0)
}

pub(crate) async fn poll_once(state: &mut CoreState) -> Result<(), AppError> {
    if state.session.is_none() {
        return Ok(());
    }
    let store = load_store(state).await?;
    let candidates = store.change_records().await?;
    let now: Timestamp = state.clock.now()?;
    let poll_state =
        PollState { applied: state.applied.clone(), paused_for_rotation: state.sync_paused };
    let input = PollInput {
        records: &candidates,
        rotation: observation(state)?,
        now,
        poll_interval_ms: state.config.sync_poll_interval(),
    };
    let plan = plan_poll(&poll_state, &input)?;
    let mut acted = false;
    for action in plan.actions {
        acted = true;
        match action {
            PollAction::PauseForRotation => {
                state.sync_paused = true;
                emit(
                    state,
                    unifs_protocol::SyncState::PausedForRotation,
                    Some(state.applied.applied_through()),
                );
            }
            PollAction::ResumeAfterRotation { .. } => {
                state.sync_paused = false;
                emit(state, unifs_protocol::SyncState::Idle, Some(state.applied.applied_through()));
            }
            PollAction::Apply { revision, name } => {
                let candidate = candidates
                    .iter()
                    .find(|candidate| candidate.name == name)
                    .ok_or(AppError::VaultCorrupt)?;
                let bytes = store.download(&candidate.object).await?;
                let header = ContainerHeader::decode(&bytes)?;
                let key_version = header.key_version();
                let keys = state.load_keys()?;
                let key = keys.key_for_version(KeyPurpose::Vault, key_version)?;
                let vault_id = state
                    .session
                    .as_ref()
                    .map(|session| session.state.vault_id())
                    .ok_or(AppError::VaultLocked)?;
                let record = unifs_vault::decode_change_record(
                    &name,
                    key,
                    key_version,
                    vault_id,
                    &bytes,
                    &decode_limits(),
                )?;
                apply_record(state, &record)?;
                state.applied.record(revision, name)?;
                update_sync_state(state, revision, record.created_at)?;
                emit(state, unifs_protocol::SyncState::Idle, Some(revision));
            }
            PollAction::Rebuild { .. } => {
                let keys = state.load_keys()?;
                let envelope_revision = state
                    .session
                    .as_ref()
                    .map(|session| session.envelope_revision)
                    .ok_or(AppError::VaultLocked)?;
                crate::vault_flow::rebuild_from_cloud(
                    state,
                    &store,
                    keys,
                    envelope_revision,
                    unifs_protocol::UnlockMethod::Password,
                    None,
                )
                .await?;
            }
        }
    }
    if acted {
        return Ok(());
    }
    let applied = state.applied.applied_through();
    let next_revision = VaultRevision(applied.0.saturating_add(1));
    let next_present =
        candidates.iter().any(|candidate| candidate.name.revision() == next_revision);
    let newest_snapshot = store.snapshots().await?.first().map(|(name, _)| name.revision());
    if !needs_snapshot_rebuild(applied, newest_snapshot, next_present) {
        return Ok(());
    }
    tracing::warn!(
        applied = applied.0,
        snapshot = newest_snapshot.map(|revision| revision.0).unwrap_or(0),
        "the device fell behind a compacted snapshot; rebuilding"
    );
    let keys = state.load_keys()?;
    let envelope_revision = state
        .session
        .as_ref()
        .map(|session| session.envelope_revision)
        .ok_or(AppError::VaultLocked)?;
    crate::vault_flow::rebuild_from_cloud(
        state,
        &store,
        keys,
        envelope_revision,
        unifs_protocol::UnlockMethod::Password,
        None,
    )
    .await?;
    emit(state, unifs_protocol::SyncState::Conflict, Some(state.applied.applied_through()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snapshot_ahead_of_a_gap_requires_a_rebuild() {
        assert!(needs_snapshot_rebuild(VaultRevision(3), Some(VaultRevision(10)), false));
        assert!(!needs_snapshot_rebuild(VaultRevision(3), Some(VaultRevision(10)), true));
        assert!(!needs_snapshot_rebuild(VaultRevision(10), Some(VaultRevision(10)), false));
        assert!(!needs_snapshot_rebuild(VaultRevision(3), None, false));
    }
}
