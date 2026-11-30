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
