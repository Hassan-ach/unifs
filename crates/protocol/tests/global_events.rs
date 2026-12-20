#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{decoded, round_trip};
use protocol::{
    AccountStatusChanged, FileFlagged, FlagReason, GlobalEvent, OperationKind, OperationProgress,
    Progress, ProgressUnit, RecoveryStatusChanged, SyncState, SyncStateChanged, VaultUnlockedEvent,
};
use types::{AccountId, AccountRole, AccountStatus, NodeId, RequestId, VaultId, VaultRevision};

const SECRET_FIXTURE: &str = include_str!("fixtures/secret_value.txt");

fn account_id() -> AccountId {
    AccountId::parse_str("11111111-1111-4111-8111-111111111111").unwrap()
}

fn node_id() -> NodeId {
    NodeId::parse_str("22222222-2222-4222-8222-222222222222").unwrap()
}

fn vault_id() -> VaultId {
    VaultId::parse_str("33333333-3333-4333-8333-333333333333").unwrap()
}

fn request_id() -> RequestId {
    RequestId::parse_str("44444444-4444-4444-8444-444444444444").unwrap()
}

fn event_samples() -> Vec<GlobalEvent> {
    vec![
        GlobalEvent::SyncStateChanged(SyncStateChanged {
            state: SyncState::PausedForRotation,
            last_synced_revision: Some(VaultRevision(42)),
            pending_local_changes: 3,
        }),
        GlobalEvent::AccountStatusChanged(AccountStatusChanged {
            account_id: account_id(),
            status: AccountStatus::Active,
            role: AccountRole::Master,
        }),
        GlobalEvent::FileFlagged(FileFlagged {
            file_id: node_id(),
            reason: FlagReason::ProviderObjectMissing,
        }),
        GlobalEvent::RecoveryStatusChanged(RecoveryStatusChanged {
            copies_present: 4,
            copies_total: 5,
        }),
        GlobalEvent::VaultLocked,
        GlobalEvent::VaultUnlocked(VaultUnlockedEvent { vault_id: vault_id() }),
        GlobalEvent::OperationProgress(OperationProgress {
            request_id: request_id(),
            kind: OperationKind::UploadFiles,
            progress: Progress { completed: 50, total: Some(100), unit: ProgressUnit::Bytes },
        }),
    ]
}

#[test]
fn every_global_event_round_trips() {
    for event in event_samples() {
        round_trip(&event);
    }
}

#[test]
fn global_event_encoding_uses_the_event_tag() {
    let event = GlobalEvent::VaultLocked;
    let mut bytes = Vec::new();
    ciborium::into_writer(&event, &mut bytes).unwrap();
    let value: ciborium::Value = ciborium::from_reader(bytes.as_slice()).unwrap();
    let map = value.as_map().unwrap();
    let tag_key = ciborium::Value::Text("event".to_owned());
    let tag_value =
        map.iter().find(|(key, _)| key == &tag_key).map(|(_, value)| value.clone()).unwrap();
    assert_eq!(tag_value, ciborium::Value::Text("VaultLocked".to_owned()));
}

#[test]
fn sync_states_cover_rotation_pause_offline_and_conflict() {
    for state in [
        SyncState::Idle,
        SyncState::Polling,
        SyncState::Committing,
        SyncState::PausedForRotation,
        SyncState::Offline,
        SyncState::Conflict,
    ] {
        let event = GlobalEvent::SyncStateChanged(SyncStateChanged {
            state,
            last_synced_revision: None,
            pending_local_changes: 0,
        });
        let restored: GlobalEvent = decoded(&event);
        match restored {
            GlobalEvent::SyncStateChanged(changed) => assert_eq!(changed.state, state),
            other => panic!("unexpected event {other:?}"),
        }
    }
}

#[test]
fn every_flag_reason_is_representable() {
    for reason in [
        FlagReason::ProviderChecksumMismatch,
        FlagReason::ProviderSizeMismatch,
        FlagReason::ProviderModified,
        FlagReason::ProviderObjectMissing,
        FlagReason::AppChecksumMismatch,
        FlagReason::AuthenticationFailed,
    ] {
        let event = GlobalEvent::FileFlagged(FileFlagged { file_id: node_id(), reason });
        let restored: GlobalEvent = decoded(&event);
        match restored {
            GlobalEvent::FileFlagged(flagged) => assert_eq!(flagged.reason, reason),
            other => panic!("unexpected event {other:?}"),
        }
    }
}

#[test]
fn no_global_event_prints_or_encodes_the_secret_fixture() {
    let text = SECRET_FIXTURE.trim();
    for event in event_samples() {
        assert!(!format!("{event:?}").contains(text));
        let mut bytes = Vec::new();
        ciborium::into_writer(&event, &mut bytes).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains(text));
    }
}

#[test]
fn vault_lock_and_unlock_are_distinct_events() {
    let locked = GlobalEvent::VaultLocked;
    let unlocked = GlobalEvent::VaultUnlocked(VaultUnlockedEvent { vault_id: vault_id() });
    match decoded::<GlobalEvent>(&locked) {
        GlobalEvent::VaultLocked => {}
        other => panic!("unexpected event {other:?}"),
    }
    match decoded::<GlobalEvent>(&unlocked) {
        GlobalEvent::VaultUnlocked(event) => assert_eq!(event.vault_id, vault_id()),
        other => panic!("unexpected event {other:?}"),
    }
}
