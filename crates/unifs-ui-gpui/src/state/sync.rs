use unifs_protocol::SyncState;
use unifs_types::{Timestamp, VaultRevision};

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
mod tests {
    use super::*;

    #[test]
    fn before_any_event_the_line_is_the_state_alone() {
        let model = SyncModel::default();
        assert_eq!(model.line(Timestamp { unix_ms: 0 }), "Sync idle");
    }

    #[test]
    fn a_revision_adds_the_time_since_the_event() {
        let mut model = SyncModel::default();
        model.observe(SyncState::Idle, Some(VaultRevision(3)), 0, Timestamp { unix_ms: 1_000 });
        assert_eq!(model.line(Timestamp { unix_ms: 6_000 }), "Up to date · Synced 5 seconds ago");
        assert_eq!(model.line(Timestamp { unix_ms: 61_000 }), "Up to date · Synced 1 minute ago");
        assert_eq!(model.line(Timestamp { unix_ms: 3_601_000 }), "Up to date · Synced 1 hour ago");
        assert_eq!(model.line(Timestamp { unix_ms: 86_401_000 }), "Up to date · Synced 1 day ago");
    }

    #[test]
    fn no_revision_keeps_the_line_to_the_state() {
        let mut model = SyncModel::default();
        model.observe(SyncState::Offline, None, 2, Timestamp { unix_ms: 1_000 });
        assert_eq!(model.line(Timestamp { unix_ms: 30_000 }), "Offline");
        assert_eq!(model.pending(), 2);
    }

    #[test]
    fn short_durations_read_as_just_now() {
        assert_eq!(duration_label(0), "just now");
        assert_eq!(duration_label(999), "just now");
        assert_eq!(duration_label(-5), "just now");
        assert_eq!(duration_label(2_000), "2 seconds");
    }

    #[test]
    fn every_sync_state_has_a_distinct_label() {
        let states = [
            SyncState::Idle,
            SyncState::Polling,
            SyncState::Committing,
            SyncState::PausedForRotation,
            SyncState::Offline,
            SyncState::Conflict,
        ];
        let mut labels = Vec::new();
        for state in states {
            let label = state_label(state);
            assert!(!labels.contains(&label));
            labels.push(label);
        }
    }
}
