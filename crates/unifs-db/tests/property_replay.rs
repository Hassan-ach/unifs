#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod fixtures;

use proptest::prelude::*;
use unifs_db::Database;
use unifs_types::{
    AccountRecordPatch, AccountRole, AccountStatus, NodeRecordPatch, SnapshotPayload, VaultOp,
};

use fixtures::{
    account_id, account_record, change_record, device_id, file_node, folder_node, node_id,
    part_record, request, snapshot_payload, vault_id, T0, T1,
};

fn snapshot() -> SnapshotPayload {
    let master = account_record(10, AccountRole::Master, AccountStatus::Active, "master");
    let secondary = account_record(11, AccountRole::Secondary, AccountStatus::Active, "second");
    snapshot_payload(
        vault_id(1),
        5,
        vec![master, secondary],
        vec![
            folder_node(1, None, "root"),
            folder_node(2, Some(node_id(1)), "folder"),
            file_node(3, Some(node_id(1)), "a.bin", 8),
            file_node(4, Some(node_id(2)), "b.bin", 4),
        ],
        vec![
            part_record(node_id(3), 0, 0, 8, account_id(11)),
            part_record(node_id(4), 0, 0, 4, account_id(11)),
        ],
    )
}

fn operation(choice: u8, name: &str) -> VaultOp {
    match choice % 8 {
        0 => VaultOp::NodeUpdated {
            node_id: node_id(2),
            patch: NodeRecordPatch { name: Some(name.to_owned()), ..NodeRecordPatch::default() },
        },
        1 => VaultOp::NodeUpdated {
            node_id: node_id(3),
            patch: NodeRecordPatch { name: Some(name.to_owned()), ..NodeRecordPatch::default() },
        },
        2 => VaultOp::NodeUpdated {
            node_id: node_id(4),
            patch: NodeRecordPatch { name: Some(name.to_owned()), ..NodeRecordPatch::default() },
        },
        3 => {
            VaultOp::ThumbnailSet { node_id: node_id(3), inline_thumbnail: Some(vec![1, 2, 3, 4]) }
        }
        4 => VaultOp::ThumbnailSet { node_id: node_id(3), inline_thumbnail: None },
        5 => VaultOp::PartsSet {
            file_id: node_id(3),
            parts: vec![part_record(node_id(3), 0, 0, 8, account_id(11))],
        },
        6 => VaultOp::PartsSet {
            file_id: node_id(3),
            parts: vec![
                part_record(node_id(3), 0, 0, 3, account_id(10)),
                part_record(node_id(3), 1, 3, 5, account_id(11)),
            ],
        },
        _ => VaultOp::AccountUpdated {
            account_id: account_id(11),
            patch: AccountRecordPatch {
                display_identifier: Some(name.to_owned()),
                ..AccountRecordPatch::default()
            },
        },
    }
}

fn records_from(choices: &[(u8, String)]) -> Vec<unifs_types::ChangeRecordHeader> {
    choices
        .iter()
        .enumerate()
        .map(|(index, (choice, name))| {
            let revision = 6 + index as u64;
            change_record(
                vault_id(1),
                revision,
                revision - 1,
                device_id(2),
                vec![operation(*choice, name)],
            )
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn live_replay_and_rebuild_are_projection_equal(
        choices in prop::collection::vec((0u8..8, "[a-z]{1,12}"), 0..20)
    ) {
        let snapshot = snapshot();
        let records = records_from(&choices);

        let mut live = Database::open_in_memory().unwrap();
        live.rebuild(&snapshot, &[], device_id(2), T0).unwrap();
        for (index, record) in records.iter().enumerate() {
            live.apply_change_record(record, &[request(1000 + index as u128)], T1)
                .unwrap();
        }

        let mut rebuilt = Database::open_in_memory().unwrap();
        let outcome = rebuilt
            .rebuild(&snapshot, &records, device_id(2), T1)
            .unwrap();

        prop_assert_eq!(outcome.applied_records, records.len());
        prop_assert_eq!(live.projection().unwrap(), rebuilt.projection().unwrap());
        prop_assert_eq!(live.local_revision().unwrap(), rebuilt.local_revision().unwrap());

        let again = rebuilt
            .rebuild(&snapshot, &records, device_id(2), T1)
            .unwrap();
        prop_assert_eq!(again, outcome);
    }
}
