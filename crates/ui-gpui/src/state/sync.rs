use protocol::SyncState;
use types::{Timestamp, VaultRevision};

#[derive(Default)]
pub struct SyncModel {
    state: Option<SyncState>,
    last_revision: Option<VaultRevision>,
    pending: u32,
    arrived_at: Option<Timestamp>,
}

impl SyncModel {
    pub fn observe(
        &mut self,
        state: SyncState,
        last_revision: Option<VaultRevision>,
        pending: u32,
        at: Timestamp,
    ) {
        self.state = Some(state);
        self.last_revision = last_revision;
        self.pending = pending;
        self.arrived_at = Some(at);
    }

    pub fn state(&self) -> Option<SyncState> {
        self.state
    }

    pub fn last_revision(&self) -> Option<VaultRevision> {
        self.last_revision
    }

    pub fn pending(&self) -> u32 {
        self.pending
    }

    pub fn line(&self, now: Timestamp) -> String {
        let Some(state) = self.state else {
            return "Sync idle".to_owned();
        };
        let label = state_label(state);
        match (self.last_revision, self.arrived_at) {
            (Some(_), Some(at)) => {
                format!("{label} · Synced {} ago", duration_label(now.unix_ms - at.unix_ms))
            }
            _ => label.to_owned(),
        }
    }
}

pub fn state_label(state: SyncState) -> &'static str {
    match state {
        SyncState::Idle => "Up to date",
        SyncState::Polling => "Checking for changes",
        SyncState::Committing => "Saving changes",
        SyncState::PausedForRotation => "Paused for key rotation",
        SyncState::Offline => "Offline",
        SyncState::Conflict => "Conflict",
    }
}

pub fn duration_label(elapsed_ms: i64) -> String {
    if elapsed_ms < 1_000 {
        return "just now".to_owned();
    }
    let seconds = elapsed_ms / 1_000;
    if seconds < 60 {
        return unit(seconds, "second");
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return unit(minutes, "minute");
    }
    let hours = minutes / 60;
    if hours < 24 {
        return unit(hours, "hour");
    }
    let days = hours / 24;
    unit(days, "day")
}

fn unit(value: i64, name: &str) -> String {
    if value == 1 {
        format!("1 {name}")
    } else {
        format!("{value} {name}s")
    }
}

#[cfg(test)]
mod tests;
