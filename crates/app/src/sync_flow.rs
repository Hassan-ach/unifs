use crypto::{ContainerHeader, KeyPurpose};
use protocol::{GlobalEvent, SyncStateChanged};
use sync::{
    plan_poll, rotation_phase, PollAction, PollInput, PollState, RebuildReason,
    RotationObservation, RotationPhase,
};
use types::{Timestamp, VaultRevision};

use crate::commit::{apply_record, decode_limits, load_store, update_sync_state};
use crate::error::AppError;
use crate::state::CoreState;

fn emit(state: &CoreState, sync: protocol::SyncState, revision: Option<VaultRevision>) {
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

pub(crate) async fn poll_once(state: &mut CoreState) -> Result<(), AppError> {
    if state.session.is_none() {
        return Ok(());
    }
    let store = load_store(state).await?;
    let candidates = store.change_records().await?;
    let newest_snapshot = store.snapshots().await?.first().map(|(name, _)| name.revision());
    let now: Timestamp = state.clock.now()?;
    let poll_state =
        PollState { applied: state.applied.clone(), paused_for_rotation: state.sync_paused };
    let input = PollInput {
        records: &candidates,
        rotation: observation(state)?,
        now,
        poll_interval_ms: state.config.sync_poll_interval(),
        snapshot_revision: newest_snapshot,
    };
    let plan = plan_poll(&poll_state, &input)?;
    for action in plan.actions {
        match action {
            PollAction::PauseForRotation => {
                state.sync_paused = true;
                emit(
                    state,
                    protocol::SyncState::PausedForRotation,
                    Some(state.applied.applied_through()),
                );
            }
            PollAction::ResumeAfterRotation { .. } => {
                state.sync_paused = false;
                emit(state, protocol::SyncState::Idle, Some(state.applied.applied_through()));
            }
            PollAction::Apply { revision, name } => {
                let candidate = sync::select_revision_winner(&candidates, revision)
                    .filter(|candidate| candidate.name == name)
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
                let record = vault::decode_change_record(
                    &name,
                    key,
                    key_version,
                    vault_id,
                    &bytes,
                    &decode_limits(state),
                )?;
                apply_record(state, &record)?;
                state.applied.record(revision, name)?;
                update_sync_state(state, revision, record.created_at)?;
                emit(state, protocol::SyncState::Idle, Some(revision));
            }
            PollAction::Rebuild { reason } => {
                if let RebuildReason::SnapshotAhead { applied_through, snapshot } = &reason {
                    tracing::warn!(
                        applied = applied_through.0,
                        snapshot = snapshot.0,
                        "the device fell behind a compacted snapshot; rebuilding"
                    );
                }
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
                    protocol::UnlockMethod::Password,
                    None,
                )
                .await?;
                if matches!(reason, RebuildReason::SnapshotAhead { .. }) {
                    emit(
                        state,
                        protocol::SyncState::Conflict,
                        Some(state.applied.applied_through()),
                    );
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
