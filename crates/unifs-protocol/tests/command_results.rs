#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{decoded, round_trip};
use unifs_protocol::{
    AccountSummary, CommandResult, NodeSummary, RecoveryKeySet, SecretString, UnlockMethod,
};
use unifs_types::{
    AccountId, AccountRole, AccountStatus, EncryptionMode, EnvelopeRevision, KeyVersion, NodeId,
    NodeKind, NodeStatus, ProviderId, VaultId,
};

fn account_id() -> AccountId {
    AccountId::parse_str("11111111-1111-4111-8111-111111111111").unwrap()
}

fn node_id() -> NodeId {
    NodeId::parse_str("22222222-2222-4222-8222-222222222222").unwrap()
}

fn parent_id() -> NodeId {
    NodeId::parse_str("55555555-5555-4555-8555-555555555555").unwrap()
}

fn vault_id() -> VaultId {
    VaultId::parse_str("33333333-3333-4333-8333-333333333333").unwrap()
}

fn node() -> NodeSummary {
    NodeSummary {
        node_id: node_id(),
        parent_id: Some(parent_id()),
        kind: NodeKind::File,
        name: "Holiday.jpg".to_owned(),
        size_bytes: Some(4096),
        stored_size_bytes: Some(4096),
        encryption_mode: Some(EncryptionMode::Encrypted),
        status: NodeStatus::Complete,
        part_count: 1,
        has_thumbnail: true,
    }
}

fn account() -> AccountSummary {
    AccountSummary {
        account_id: account_id(),
        provider: ProviderId::Gdrive,
        display_identifier: "person@example.com".to_owned(),
        status: AccountStatus::Active,
        role: AccountRole::Master,
        total_capacity_bytes: Some(100_000),
        used_capacity_bytes: Some(25_000),
    }
}

fn keys() -> RecoveryKeySet {
    RecoveryKeySet::new([
        SecretString::new("alpha-key-0001"),
        SecretString::new("bravo-key-0002"),
        SecretString::new("charlie-key-0003"),
        SecretString::new("delta-key-0004"),
        SecretString::new("echo-key-0005"),
    ])
}

fn result_samples() -> Vec<CommandResult> {
    vec![
        CommandResult::AccountConnected { account: account() },
        CommandResult::AccountDisconnected { account_id: account_id() },
        CommandResult::AccountRemoved { account_id: account_id() },
        CommandResult::VaultCreated {
            vault_id: vault_id(),
            encryption_default: EncryptionMode::Plain,
            recovery_keys: None,
        },
        CommandResult::VaultUnlocked {
            vault_id: vault_id(),
            envelope_revision: EnvelopeRevision(4),
            method: UnlockMethod::Password,
            recovery_keys: None,
        },
        CommandResult::PasswordChanged { envelope_revision: EnvelopeRevision(5) },
        CommandResult::RecoveryKeysRegenerated { keys: keys() },
        CommandResult::RecoveryKeysConfirmed,
        CommandResult::VaultKeyRotated {
            key_version: KeyVersion(2),
            envelope_revision: EnvelopeRevision(6),
            recovery_keys: None,
        },
        CommandResult::UploadCompleted { files: vec![node()] },
        CommandResult::DownloadCompleted { file_id: node_id(), bytes_written: 4096 },
        CommandResult::FolderCreated {
            folder: NodeSummary { kind: NodeKind::Folder, name: "Photos".to_owned(), ..node() },
        },
        CommandResult::Renamed { node_id: node_id(), name: "Renamed.jpg".to_owned() },
        CommandResult::Moved { node_id: node_id(), parent_id: parent_id() },
        CommandResult::Deleted { node_id: node_id() },
        CommandResult::EncryptionDefaultSet { mode: EncryptionMode::Encrypted },
        CommandResult::OperationCancelled {
            target_request_id: unifs_types::RequestId::parse_str(
                "44444444-4444-4444-8444-444444444444",
            )
            .unwrap(),
        },
    ]
}

#[test]
fn every_command_result_round_trips() {
    for result in result_samples() {
        round_trip(&result);
    }
}

#[test]
fn recovery_key_result_never_prints_a_key() {
    let result = CommandResult::RecoveryKeysRegenerated { keys: keys() };
    let rendered = format!("{result:?}");
    assert!(rendered.contains("[redacted]"));
    for key in keys().keys() {
        assert!(!rendered.contains(key.expose_secret()));
    }
}

#[test]
fn vault_unlocked_distinguishes_password_and_recovery_key() {
    for method in [UnlockMethod::Password, UnlockMethod::RecoveryKey] {
        let result = CommandResult::VaultUnlocked {
            vault_id: vault_id(),
            envelope_revision: EnvelopeRevision(7),
            method,
            recovery_keys: None,
        };
        let restored: CommandResult = decoded(&result);
        match restored {
            CommandResult::VaultUnlocked { method: restored_method, envelope_revision, .. } => {
                assert_eq!(restored_method, method);
                assert_eq!(envelope_revision, EnvelopeRevision(7));
            }
            other => panic!("unexpected result {other:?}"),
        }
    }
}

#[test]
fn account_summary_redacts_the_display_identifier_in_debug() {
    let rendered = format!("{:?}", account());
    assert!(!rendered.contains("person@example.com"));
    assert!(rendered.contains("[redacted]"));
}

#[test]
fn node_summary_preserves_split_encryption_and_integrity_indicators() {
    let summary = NodeSummary { part_count: 3, status: NodeStatus::Flagged, ..node() };
    let restored: NodeSummary = decoded(&summary);
    assert_eq!(restored, summary);
    assert_eq!(restored.part_count, 3);
    assert_eq!(restored.encryption_mode, Some(EncryptionMode::Encrypted));
    assert_eq!(restored.status, NodeStatus::Flagged);
}

#[test]
fn upload_result_carries_every_uploaded_node() {
    let result = CommandResult::UploadCompleted {
        files: vec![
            node(),
            NodeSummary { node_id: parent_id(), name: "Second.jpg".to_owned(), ..node() },
        ],
    };
    let restored: CommandResult = decoded(&result);
    match restored {
        CommandResult::UploadCompleted { files } => assert_eq!(files.len(), 2),
        other => panic!("unexpected result {other:?}"),
    }
}

#[test]
fn recovery_key_results_travel_without_leaking_into_debug() {
    let result = CommandResult::VaultCreated {
        vault_id: vault_id(),
        encryption_default: EncryptionMode::Plain,
        recovery_keys: Some(keys()),
    };
    let restored: CommandResult = decoded(&result);
    match restored {
        CommandResult::VaultCreated { recovery_keys: Some(set), .. } => {
            assert_eq!(set.keys().len(), 5);
            for key in set.keys() {
                assert!(!format!("{set:?}").contains(key.expose_secret()));
            }
        }
        other => panic!("unexpected result {other:?}"),
    }
    let rotated = CommandResult::VaultKeyRotated {
        key_version: KeyVersion(2),
        envelope_revision: EnvelopeRevision(6),
        recovery_keys: Some(keys()),
    };
    let restored: CommandResult = decoded(&rotated);
    assert!(matches!(restored, CommandResult::VaultKeyRotated { recovery_keys: Some(_), .. }));
}
