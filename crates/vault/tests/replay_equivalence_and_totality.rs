#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use support::*;

use proptest::prelude::*;
use uuid::Uuid;

use ::support::test_util::FixedSeedRng;
use types::{
    AccountId, AccountRecord, AccountRecordPatch, AccountRole, AccountStatus, EncryptionMode,
    KeyVersion, NodeId, NodeRecordPatch, NodeStatus, PendingVaultOpKind, PendingVaultOpSummary,
    StorageConfigPatch, ValidateShape, VaultOp, VaultRevision,
};

use vault::{
    decode_change_record, decode_change_record_payload, decode_snapshot, decode_snapshot_payload,
    encode_change_record, encode_snapshot, encode_snapshot_payload, replay, ChangeRecordName,
    DecodeLimits, EncodeOptions, SnapshotObjectName,
};

#[derive(Default)]
struct Script {
    folders: Vec<NodeId>,
    empty_folders: Vec<NodeId>,
    files: Vec<NodeId>,
    pending: Vec<Uuid>,
    removable_accounts: Vec<AccountId>,
    next_folder: u64,
    next_file: u64,
    next_account: u64,
    next_pending: u64,
    name_counter: u64,
}

impl Script {
    fn new() -> Self {
        Self {
            folders: vec![root_id(), folder_id()],
            empty_folders: Vec::new(),
            files: vec![file_id(), deleting_file_id()],
            pending: vec![pending_op_id()],
            removable_accounts: Vec::new(),
            next_folder: 1_000,
            next_file: 3_000,
            next_account: 4_000,
            next_pending: 5_000,
            name_counter: 1,
        }
    }

    fn take_folder(&self, choice: u8) -> Option<NodeId> {
        if self.folders.is_empty() {
            return None;
        }
        self.folders.get(usize::from(choice) % self.folders.len()).copied()
    }

    fn take_file(&self, choice: u8) -> Option<NodeId> {
        if self.files.is_empty() {
            return None;
        }
        self.files.get(usize::from(choice) % self.files.len()).copied()
    }

    fn take_pending(&mut self, choice: u8) -> Option<Uuid> {
        if self.pending.is_empty() {
            return None;
        }
        let index = usize::from(choice) % self.pending.len();
        Some(self.pending.remove(index))
    }

    fn take_removable_account(&mut self, choice: u8) -> Option<AccountId> {
        if self.removable_accounts.is_empty() {
            return None;
        }
        let index = usize::from(choice) % self.removable_accounts.len();
        Some(self.removable_accounts.remove(index))
    }

    fn use_parent(&mut self, parent: NodeId) {
        self.empty_folders.retain(|folder| *folder != parent);
    }

    fn step(&mut self, choice: u8) -> Option<VaultOp> {
        self.name_counter += 1;
        match choice % 24 {
            0 => Some(VaultOp::AccountUpdated {
                account_id: backup_account_id(),
                patch: AccountRecordPatch {
                    status: Some(if choice & 1 == 0 {
                        AccountStatus::Active
                    } else {
                        AccountStatus::Disconnected
                    }),
                    ..Default::default()
                },
            }),
            1 => Some(VaultOp::AccountUpdated {
                account_id: master_account_id(),
                patch: AccountRecordPatch {
                    display_identifier: Some(format!("master-{}@example.test", self.name_counter)),
                    total_capacity_bytes: Some(Some(u64::from(choice) * 1_000)),
                    ..Default::default()
                },
            }),
            2 => {
                let id = AccountId::from_uuid(Uuid::from_u128(self.next_account.into()));
                self.next_account += 1;
                self.removable_accounts.push(id);
                Some(VaultOp::AccountAdded {
                    record: AccountRecord {
                        account_id: id,
                        provider: types::ProviderId::Gdrive,
                        display_identifier: format!("suite-{}@example.test", self.name_counter),
                        status: AccountStatus::Active,
                        role: AccountRole::Secondary,
                        total_capacity_bytes: None,
                        used_capacity_bytes: None,
                        provider_references: Default::default(),
                    },
                })
            }
            3 => self
                .take_removable_account(choice)
                .map(|account_id| VaultOp::AccountRemoved { account_id }),
            4..=6 => self.take_file(choice).map(|node_id| VaultOp::NodeUpdated {
                node_id,
                patch: NodeRecordPatch {
                    name: Some(format!("renamed-{}.bin", self.name_counter)),
                    modified_at: Some(timestamp(NOW_MS + i64::from(choice))),
                    status: Some(if choice & 1 == 0 {
                        NodeStatus::Complete
                    } else {
                        NodeStatus::Flagged
                    }),
                    ..Default::default()
                },
            }),
            7 | 8 => {
                let node_id = self.take_file(choice);
                let new_parent_id = self.take_folder(choice);
                match (node_id, new_parent_id) {
                    (Some(node_id), Some(new_parent_id)) => {
                        self.use_parent(new_parent_id);
                        Some(VaultOp::NodeMoved { node_id, new_parent_id })
                    }
                    _ => None,
                }
            }
            9 | 10 => self.take_file(choice).map(|node_id| {
                let count = u32::from(choice >> 5) % 4;
                let parts = (0..count)
                    .map(|index| {
                        part(node_id, index, secondary_account_id(), 1 + u64::from(choice))
                    })
                    .collect();
                VaultOp::PartsSet { file_id: node_id, parts }
            }),
            11 => self.take_file(choice).map(|node_id| VaultOp::ThumbnailSet {
                node_id,
                inline_thumbnail: if choice & 1 == 0 {
                    Some(vec![choice; usize::from(choice % 8)])
                } else {
                    None
                },
            }),
            12 => Some(VaultOp::ConfigChanged {
                patch: StorageConfigPatch {
                    encryption_default: Some(if choice & 1 == 0 {
                        EncryptionMode::Encrypted
                    } else {
                        EncryptionMode::Plain
                    }),
                    ..Default::default()
                },
            }),
            13 | 14 => {
                let id = Uuid::from_u128(self.next_pending.into());
                self.next_pending += 1;
                self.pending.push(id);
                let kind = match choice % 3 {
                    0 => PendingVaultOpKind::Migration,
                    1 => PendingVaultOpKind::RecoverySetReplacement,
                    _ => PendingVaultOpKind::MasterAccountMove,
                };
                Some(VaultOp::PendingOpSet {
                    summary: PendingVaultOpSummary {
                        op_id: id,
                        kind,
                        started_by_device: device_id(),
                        started_at: now(),
                        subject_account_id: None,
                        note: Some(format!("suite-{}", self.name_counter)),
                    },
                })
            }
            15 | 16 => self.take_pending(choice).map(|op_id| VaultOp::PendingOpCleared { op_id }),
            17 | 18 => self.take_folder(choice).map(|parent| {
                let id = NodeId::from_uuid(Uuid::from_u128(self.next_folder.into()));
                self.next_folder += 1;
                self.use_parent(parent);
                self.folders.push(id);
                self.empty_folders.push(id);
                VaultOp::NodeCreated {
                    record: folder(
                        Some(parent),
                        id,
                        &format!("suite-folder-{}", self.name_counter),
                    ),
                }
            }),
            19 => self.take_folder(choice).map(|parent| {
                let id = NodeId::from_uuid(Uuid::from_u128(self.next_file.into()));
                self.next_file += 1;
                self.use_parent(parent);
                self.files.push(id);
                VaultOp::NodeCreated {
                    record: file(
                        parent,
                        id,
                        &format!("suite-file-{}.bin", self.name_counter),
                        NodeStatus::Pending,
                    ),
                }
            }),
            20 => {
                if self.empty_folders.is_empty() {
                    return None;
                }
                let index = usize::from(choice) % self.empty_folders.len();
                let node_id = self.empty_folders.remove(index);
                self.folders.retain(|folder| *folder != node_id);
                Some(VaultOp::NodeDeleted { node_id })
            }
            21 => {
                if self.files.is_empty() {
                    return None;
                }
                let index = usize::from(choice) % self.files.len();
                let node_id = self.files.remove(index);
                Some(VaultOp::NodeDeleted { node_id })
            }
            22 => self.take_folder(choice).map(|node_id| VaultOp::NodeUpdated {
                node_id,
                patch: NodeRecordPatch {
                    name: Some(format!("folder-{}", self.name_counter)),
                    ..Default::default()
                },
            }),
            _ => self.take_file(choice).map(|node_id| VaultOp::NodeUpdated {
                node_id,
                patch: NodeRecordPatch {
                    modified_at: Some(timestamp(NOW_MS + i64::from(choice))),
                    ..Default::default()
                },
            }),
        }
    }
}

fn build_script(choices: &[u8]) -> Vec<VaultOp> {
    let mut script = Script::new();
    let mut operations = Vec::new();
    for choice in choices {
        if let Some(operation) = script.step(*choice) {
            operations.push(operation);
        }
    }
    operations
}

fn records_for(base: VaultRevision, operations: Vec<VaultOp>) -> Vec<types::ChangeRecordHeader> {
    let mut revision = base.0;
    let mut records = Vec::new();
    for operation in operations {
        revision += 1;
        records.push(record(revision, revision - 1, vec![operation]));
    }
    records
}

#[test]
fn compaction_at_every_split_preserves_the_live_state() {
    let base = base_snapshot();
    let operations = build_script(&[2, 17, 9, 19, 7, 12, 13, 5, 21, 20, 15, 0, 4, 10, 18, 3]);
    let records = records_for(base.revision, operations);
    let live = replay(&base, &records).unwrap();
    live.to_snapshot_payload(now()).validate_shape().unwrap();

    for split in 0..=records.len() {
        let partial = replay(&base, records.get(..split).unwrap()).unwrap();
        let snapshot = partial.to_snapshot_payload(now());
        let encoded = encode_snapshot_payload(&snapshot).unwrap();
        let decoded = decode_snapshot_payload(&encoded).unwrap();
        let resumed = replay(&decoded, records.get(split..).unwrap()).unwrap();
        assert_eq!(
            resumed.to_snapshot_payload(now()),
            live.to_snapshot_payload(now()),
            "split at {split}"
        );
        assert_eq!(resumed.revision(), live.revision());
    }
}

#[test]
fn a_compacted_snapshot_survives_the_container() {
    let base = base_snapshot();
    let operations = build_script(&[2, 17, 9, 7, 12, 19, 10, 21, 20]);
    let records = records_for(base.revision, operations);
    let live = replay(&base, &records).unwrap();
    let split = records.len() / 2;
    let partial = replay(&base, records.get(..split).unwrap()).unwrap();
    let snapshot = partial.to_snapshot_payload(now());
    let name = SnapshotObjectName::new(snapshot.revision);
    let key = crypto::SecretKey::from_bytes([0x42; 32]);
    let options = EncodeOptions::new(256, 3);
    let bytes =
        encode_snapshot(&name, &snapshot, &key, &options, &mut FixedSeedRng::new(3)).unwrap();
    let decoded =
        decode_snapshot(&name, &key, base.vault_id, &bytes, &DecodeLimits::new(1_000_000)).unwrap();
    let resumed = replay(&decoded, records.get(split..).unwrap()).unwrap();
    assert_eq!(resumed.to_snapshot_payload(now()), live.to_snapshot_payload(now()));
}

#[test]
fn equal_states_encode_to_equivalent_snapshots_with_independent_nonces() {
    let base = base_snapshot();
    let records = records_for(base.revision, build_script(&[2, 17, 9, 10]));
    let state = replay(&base, &records).unwrap();
    let snapshot = state.to_snapshot_payload(now());
    let name = SnapshotObjectName::new(snapshot.revision);
    let key = crypto::SecretKey::from_bytes([0x51; 32]);
    let options = EncodeOptions::new(128, 3);
    let first =
        encode_snapshot(&name, &snapshot, &key, &options, &mut FixedSeedRng::new(1)).unwrap();
    let second =
        encode_snapshot(&name, &snapshot, &key, &options, &mut FixedSeedRng::new(2)).unwrap();
    assert_ne!(first, second);
    let limits = DecodeLimits::new(1_000_000);
    let first = decode_snapshot(&name, &key, base.vault_id, &first, &limits).unwrap();
    let second = decode_snapshot(&name, &key, base.vault_id, &second, &limits).unwrap();
    assert_eq!(first, second);
}

#[test]
fn every_byte_flip_in_a_change_record_container_is_rejected() {
    let name = ChangeRecordName::from_suffix(VaultRevision(2), [7, 7, 7, 7]);
    let key = crypto::SecretKey::from_bytes([0x42; 32]);
    let bytes = encode_change_record(
        &name,
        &record(2, 1, vec![VaultOp::AccountRemoved { account_id: backup_account_id() }]),
        &key,
        KeyVersion(1),
        &EncodeOptions::new(64, 3),
        &mut FixedSeedRng::new(4),
    )
    .unwrap();
    for position in 0..bytes.len() {
        let mut tampered = bytes.clone();
        let byte = tampered.get_mut(position).unwrap();
        *byte ^= 1;
        let result = decode_change_record(
            &name,
            &key,
            KeyVersion(1),
            vault_id(),
            &tampered,
            &DecodeLimits::new(1_000_000),
        );
        assert!(result.is_err(), "flip at byte {position} was accepted");
    }
}

#[test]
fn a_state_round_trips_through_the_snapshot_payload_codec() {
    let base = base_snapshot();
    let records = records_for(base.revision, build_script(&[2, 17, 9, 19, 7, 12, 13, 5]));
    let state = replay(&base, &records).unwrap();
    let payload = state.to_snapshot_payload(now());
    let decoded = decode_snapshot_payload(&encode_snapshot_payload(&payload).unwrap()).unwrap();
    assert_eq!(decoded, payload);
    let resumed = replay(&decoded, &[]).unwrap();
    assert_eq!(resumed.to_snapshot_payload(now()), payload);
}

fn script() -> impl Strategy<Value = Vec<u8>> {
    proptest::collection::vec(any::<u8>(), 0..60)
}

proptest! {
    #[test]
    fn replay_after_compaction_equals_full_replay(choices in script()) {
        let base = base_snapshot();
        let operations = build_script(&choices);
        let records = records_for(base.revision, operations);
        let live = replay(&base, &records).unwrap();
        let split = records.len() / 2;
        let partial = replay(&base, records.get(..split).unwrap()).unwrap();
        let snapshot = partial.to_snapshot_payload(now());
        let decoded = decode_snapshot_payload(&encode_snapshot_payload(&snapshot).unwrap()).unwrap();
        let resumed = replay(&decoded, records.get(split..).unwrap()).unwrap();
        prop_assert_eq!(resumed.to_snapshot_payload(now()), live.to_snapshot_payload(now()));
        prop_assert_eq!(resumed.revision(), live.revision());
    }

    #[test]
    fn arbitrary_large_byte_strings_never_panic_the_decoders(
        bytes in proptest::collection::vec(any::<u8>(), 0..4096)
    ) {
        let _ = decode_snapshot_payload(&bytes);
        let _ = decode_change_record_payload(&bytes);
    }
}
