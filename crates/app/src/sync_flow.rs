use crypto::{ContainerHeader, EnvelopeKeys, KeyPurpose};
use protocol::{GlobalEvent, SyncStateChanged};
use sync::{
    plan_poll, rotation_phase, AppliedLog, PollAction, PollInput, PollState, RebuildReason,
    RotationObservation, RotationPhase,
};
use types::{EnvelopeRevision, Timestamp, VaultId, VaultRevision};
use vault::{ChangeRecordName, DecodeLimits};

use crate::commit::{apply_record, decode_limits, load_store, update_sync_state};
use crate::error::AppError;
use crate::objects::VaultStore;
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

pub(crate) struct PollSnapshot {
    store: VaultStore,
    applied: AppliedLog,
    paused: bool,
    observation: RotationObservation,
    poll_interval_ms: u64,
    now: Timestamp,
    keys: EnvelopeKeys,
    vault_id: VaultId,
    limits: DecodeLimits,
    envelope_revision: EnvelopeRevision,
    revision: VaultRevision,
}

pub(crate) enum PollWork {
    PauseForRotation,
    ResumeAfterRotation,
    Apply {
        revision: VaultRevision,
        name: ChangeRecordName,
        record: types::ChangeRecordHeader,
    },
    Rebuild {
        reason: RebuildReason,
        snapshot: Box<types::SnapshotPayload>,
        download: Box<crate::vault_rebuild::RebuildDownload>,
    },
}

pub(crate) async fn prepare(state: &mut CoreState) -> Result<Option<PollSnapshot>, AppError> {
    if state.session.is_none() || state.background_work_in_progress() {
        return Ok(None);
    }
    let store = load_store(state).await?;
    let now = state.clock.now()?;
    let observation = observation(state)?;
    let poll_interval_ms = state.config.sync_poll_interval();
    let paused = state.sync_paused;
    let applied = state.applied.clone();
    let keys = state.load_keys()?;
    let limits = decode_limits(state);
    let (vault_id, envelope_revision, revision) = state
        .session
        .as_ref()
        .map(|session| {
            (session.state.vault_id(), session.envelope_revision, session.state.revision())
        })
        .ok_or(AppError::VaultLocked)?;
    Ok(Some(PollSnapshot {
        store,
        applied,
        paused,
        observation,
        poll_interval_ms,
        now,
        keys,
        vault_id,
        limits,
        envelope_revision,
        revision,
    }))
}

pub(crate) async fn plan(snapshot: &PollSnapshot) -> Result<Vec<PollWork>, AppError> {
    let candidates = snapshot.store.change_records().await?;
    let newest_snapshot =
        snapshot.store.snapshots().await?.first().map(|(name, _)| name.revision());
    let poll_state =
        PollState { applied: snapshot.applied.clone(), paused_for_rotation: snapshot.paused };
    let input = PollInput {
        records: &candidates,
        rotation: snapshot.observation,
        now: snapshot.now,
        poll_interval_ms: snapshot.poll_interval_ms,
        snapshot_revision: newest_snapshot,
    };
    let plan = plan_poll(&poll_state, &input)?;
    let mut work = Vec::new();
    for action in plan.actions {
        match action {
            PollAction::PauseForRotation => work.push(PollWork::PauseForRotation),
            PollAction::ResumeAfterRotation { .. } => work.push(PollWork::ResumeAfterRotation),
            PollAction::Apply { revision, name } => {
                let candidate = sync::select_revision_winner(&candidates, revision)
                    .filter(|candidate| candidate.name == name)
                    .ok_or(AppError::VaultCorrupt)?;
                let bytes = snapshot.store.download(&candidate.object).await?;
                let header = ContainerHeader::decode(&bytes)?;
                let key_version = header.key_version();
                let key = snapshot.keys.key_for_version(KeyPurpose::Vault, key_version)?;
                let record = vault::decode_change_record(
                    &name,
                    key,
                    key_version,
                    snapshot.vault_id,
                    &bytes,
                    &snapshot.limits,
                )?;
                work.push(PollWork::Apply { revision, name, record });
            }
            PollAction::Rebuild { reason } => {
                let snapshot_payload = crate::vault_rebuild::find_bootstrap_snapshot(
                    &snapshot.store,
                    &snapshot.keys,
                    Some(snapshot.vault_id),
                    &snapshot.limits,
                )
                .await?;
                let download = crate::vault_rebuild::download_rebuild(
                    &snapshot.store,
                    &snapshot.keys,
                    snapshot.vault_id,
                    &snapshot_payload,
                    &snapshot.limits,
                )
                .await?;
                work.push(PollWork::Rebuild {
                    reason,
                    snapshot: Box::new(snapshot_payload),
                    download: Box::new(download),
                });
            }
        }
    }
    Ok(work)
}

pub(crate) async fn apply(
    state: &mut CoreState,
    snapshot: PollSnapshot,
    work: Vec<PollWork>,
) -> Result<(), AppError> {
    if state.background_work_in_progress() {
        return Ok(());
    }
    if state.session.as_ref().map(|session| session.state.vault_id()) != Some(snapshot.vault_id) {
        return Ok(());
    }
    for item in work {
        match item {
            PollWork::PauseForRotation => {
                state.sync_paused = true;
                emit(
                    state,
                    protocol::SyncState::PausedForRotation,
                    Some(state.applied.applied_through()),
                );
            }
            PollWork::ResumeAfterRotation => {
                state.sync_paused = false;
                emit(state, protocol::SyncState::Idle, Some(state.applied.applied_through()));
            }
            PollWork::Apply { revision, name, record } => {
                if revision.0 <= state.applied.applied_through().0 {
                    continue;
                }
                apply_record(state, &record)?;
                state.applied.record(revision, name)?;
                update_sync_state(state, revision, record.created_at)?;
                emit(state, protocol::SyncState::Idle, Some(revision));
            }
            PollWork::Rebuild { reason, snapshot: payload, download } => {
                let unchanged = state.session.as_ref().is_some_and(|session| {
                    session.state.vault_id() == snapshot.vault_id
                        && session.envelope_revision == snapshot.envelope_revision
                        && session.state.revision() == snapshot.revision
                });
                if !unchanged {
                    tracing::debug!(
                        "discarding a rebuild because the vault changed while it was prepared"
                    );
                    continue;
                }
                if let RebuildReason::SnapshotAhead { applied_through, snapshot } = &reason {
                    tracing::warn!(
                        applied = applied_through.0,
                        snapshot = snapshot.0,
                        "the device fell behind a compacted snapshot; rebuilding"
                    );
                }
                let keys = state.load_keys()?;
                let (vault_id, snapshot_accounts, mut rebinds) =
                    crate::vault_rebuild::begin_rebind(state, &payload, &snapshot.store)?;
                let rebuilt = crate::vault_rebuild::prepare_rebuild(
                    state,
                    &snapshot.store,
                    &keys,
                    snapshot.envelope_revision,
                    &payload,
                    &snapshot_accounts,
                    &mut rebinds,
                    *download,
                )
                .await;
                let prepared = match rebuilt {
                    Ok(prepared) => prepared,
                    Err(error) => {
                        rebinds.rollback(state, vault_id);
                        return Err(error);
                    }
                };
                crate::vault_rebuild::publish_rebuilt(
                    state,
                    vault_id,
                    snapshot.envelope_revision,
                    protocol::UnlockMethod::Password,
                    None,
                    prepared,
                    &mut rebinds,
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
pub(crate) async fn poll_once(state: &mut CoreState) -> Result<(), AppError> {
    let Some(snapshot) = prepare(state).await? else {
        return Ok(());
    };
    let work = plan(&snapshot).await?;
    apply(state, snapshot, work).await
}

#[cfg(test)]
mod tests;
