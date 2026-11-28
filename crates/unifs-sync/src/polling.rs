use std::collections::{BTreeMap, BTreeSet};

use unifs_vault::ChangeRecordName;

use unifs_types::{Timestamp, VaultRevision};

use crate::error::Error;
use crate::revision::{select_revision_winner, RevisionCandidate};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppliedLog {
    applied_through: VaultRevision,
    winners: BTreeMap<u64, ChangeRecordName>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RotationObservation {
    None,
    StartedBySelf,
    StartedByOther,
    Finished,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RebuildReason {
    LateWinner { revision: VaultRevision, applied: ChangeRecordName, arriving: ChangeRecordName },
    SnapshotAhead { applied_through: VaultRevision, snapshot: VaultRevision },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PollAction {
    Apply { revision: VaultRevision, name: ChangeRecordName },
    Rebuild { reason: RebuildReason },
    PauseForRotation,
    ResumeAfterRotation { request_password: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PollPlan {
    pub actions: Vec<PollAction>,
    pub next_poll_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PollState {
    pub applied: AppliedLog,
    pub paused_for_rotation: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct PollInput<'a> {
    pub records: &'a [RevisionCandidate],
    pub rotation: RotationObservation,
    pub now: Timestamp,
    pub poll_interval_ms: u64,
    pub snapshot_revision: Option<VaultRevision>,
}

impl AppliedLog {
    #[must_use]
    pub fn empty() -> Self {
        Self { applied_through: VaultRevision(0), winners: BTreeMap::new() }
    }

    pub fn new(
        applied_through: VaultRevision,
        winners: BTreeMap<u64, ChangeRecordName>,
    ) -> Result<Self, Error> {
        if winners.keys().any(|revision| *revision > applied_through.0) {
            return Err(Error::poll_inconsistent());
        }
        Ok(Self { applied_through, winners })
    }

    #[must_use]
    pub fn applied_through(&self) -> VaultRevision {
        self.applied_through
    }

    #[must_use]
    pub fn winner(&self, revision: VaultRevision) -> Option<ChangeRecordName> {
        self.winners.get(&revision.0).copied()
    }

    pub fn record(&mut self, revision: VaultRevision, name: ChangeRecordName) -> Result<(), Error> {
        if revision.0 <= self.applied_through.0 {
            if !self.winners.contains_key(&revision.0) {
                return Err(Error::poll_out_of_order());
            }
            self.winners.insert(revision.0, name);
            return Ok(());
        }
        let next = self.applied_through.0.checked_add(1).ok_or_else(Error::poll_out_of_order)?;
        if revision.0 != next {
            return Err(Error::poll_out_of_order());
        }
        self.winners.insert(revision.0, name);
        self.applied_through = revision;
        Ok(())
    }

    #[must_use]
    pub fn prune_below(&self, revision: VaultRevision) -> Self {
        let winners = self
            .winners
            .iter()
            .filter(|(applied, _)| **applied > revision.0)
            .map(|(applied, name)| (*applied, *name))
            .collect();
        Self { applied_through: self.applied_through, winners }
    }

    fn winners(&self) -> impl Iterator<Item = (VaultRevision, &ChangeRecordName)> {
        self.winners.iter().map(|(revision, name)| (VaultRevision(*revision), name))
    }
}

pub fn plan_poll(state: &PollState, input: &PollInput<'_>) -> Result<PollPlan, Error> {
    let next_poll_at = next_poll_at(input.now, input.poll_interval_ms);

    if state.paused_for_rotation {
        let actions = match input.rotation {
            RotationObservation::Finished => {
                vec![PollAction::ResumeAfterRotation { request_password: true }]
            }
            _ => Vec::new(),
        };
        return Ok(PollPlan { actions, next_poll_at });
    }

    if input.rotation == RotationObservation::StartedByOther {
        return Ok(PollPlan { actions: vec![PollAction::PauseForRotation], next_poll_at });
    }

    let winners = grouped_winners(input.records);

    for (revision, applied) in state.applied.winners() {
        if let Some(arriving) = winners.get(&revision.0) {
            if arriving.name != *applied {
                return Ok(PollPlan {
                    actions: vec![PollAction::Rebuild {
                        reason: RebuildReason::LateWinner {
                            revision,
                            applied: *applied,
                            arriving: arriving.name,
                        },
                    }],
                    next_poll_at,
                });
            }
        }
    }

    let mut actions = Vec::new();
    let mut next = state.applied.applied_through().0.checked_add(1);
    while let Some(revision) = next {
        let Some(winner) = winners.get(&revision) else {
            break;
        };
        actions.push(PollAction::Apply { revision: VaultRevision(revision), name: winner.name });
        next = revision.checked_add(1);
    }

    if actions.is_empty() {
        let applied = state.applied.applied_through();
        let next_revision = applied.0.saturating_add(1);
        let missing = !winners.contains_key(&next_revision);
        if let (true, Some(snapshot)) = (missing, input.snapshot_revision) {
            if snapshot.0 > applied.0 {
                return Ok(PollPlan {
                    actions: vec![PollAction::Rebuild {
                        reason: RebuildReason::SnapshotAhead { applied_through: applied, snapshot },
                    }],
                    next_poll_at,
                });
            }
        }
    }

    Ok(PollPlan { actions, next_poll_at })
}

fn grouped_winners(records: &[RevisionCandidate]) -> BTreeMap<u64, RevisionCandidate> {
    let revisions: BTreeSet<u64> =
        records.iter().map(|candidate| candidate.name.revision().0).collect();
    revisions
        .into_iter()
        .filter_map(|revision| {
            select_revision_winner(records, VaultRevision(revision))
                .map(|winner| (revision, winner))
        })
        .collect()
}

fn next_poll_at(now: Timestamp, poll_interval_ms: u64) -> Timestamp {
    let interval = i64::try_from(poll_interval_ms).unwrap_or(i64::MAX);
    Timestamp { unix_ms: now.unix_ms.saturating_add(interval) }
}
