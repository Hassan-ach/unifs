#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use support::*;

use ::support::test_util::FixedSeedRng;
use crypto::{
    compress_vault_object, encrypt_container, ContainerContentType, ContainerHeader, SecretKey,
};
use types::{BindingId, KeyVersion, NodeId, SnapshotPayload, VaultOp, VaultRevision};

use vault::{
    change_record_inline_thumbnail_bytes, decode_change_record, decode_snapshot,
    encode_change_record, encode_snapshot, encode_snapshot_payload,
    snapshot_inline_thumbnail_bytes, ChangeRecordName, DecodeLimits, EncodeOptions,
    SnapshotObjectName, VaultState, INLINE_THUMBNAIL_BUDGET_BYTES,
};

const TINY_BUDGET: usize = 8;

fn test_key() -> SecretKey {
    SecretKey::from_bytes([0x42; 32])
}

fn options() -> EncodeOptions {
    EncodeOptions::new(64, 3)
}

fn small_budget() -> EncodeOptions {
    options().with_inline_thumbnail_budget(TINY_BUDGET)
}

fn limits() -> DecodeLimits {
    DecodeLimits::new(1_000_000)
}

fn snapshot_name() -> SnapshotObjectName {
    SnapshotObjectName::new(VaultRevision(1))
}

fn thumbnail(snapshot: &mut SnapshotPayload, index: usize, bytes: u8) {
    let node = snapshot.nodes.get_mut(index).expect("node index");
    node.inline_thumbnail = Some(vec![bytes; 4]);
}

fn kept_ids(snapshot: &SnapshotPayload) -> Vec<NodeId> {
    let mut ids: Vec<NodeId> = snapshot
        .nodes
        .iter()
        .filter(|node| node.inline_thumbnail.is_some())
        .map(|node| node.node_id)
        .collect();
    ids.sort();
    ids
}

fn seal_snapshot(snapshot: &SnapshotPayload) -> Vec<u8> {
    let logical = encode_snapshot_payload(snapshot).unwrap();
    let compressed = compress_vault_object(&logical, 3).unwrap();
    let mut rng = FixedSeedRng::new(5);
    let header = ContainerHeader::new(
        ContainerContentType::Snapshot,
        KeyVersion(1),
        64,
        BindingId::from_bytes(vault_id().wire_bytes()),
        1,
        &mut rng,
    )
    .unwrap();
    encrypt_container(&test_key(), &header, &compressed).unwrap()
}

#[test]
fn the_budget_is_a_quarter_of_the_default_decode_limit() {
    assert_eq!(INLINE_THUMBNAIL_BUDGET_BYTES, 32 * 1024 * 1024);
    assert_eq!(options().inline_thumbnail_budget(), INLINE_THUMBNAIL_BUDGET_BYTES);
}

#[test]
fn under_budget_snapshots_round_trip_unchanged() {
    let mut snapshot = base_snapshot();
    thumbnail(&mut snapshot, 0, 1);
    thumbnail(&mut snapshot, 1, 2);
    let bytes = encode_snapshot(
        &snapshot_name(),
        &snapshot,
        &test_key(),
        &options(),
        &mut FixedSeedRng::new(5),
    )
    .unwrap();
    let decoded =
        decode_snapshot(&snapshot_name(), &test_key(), vault_id(), &bytes, &limits()).unwrap();
    assert_eq!(decoded, snapshot);
}

#[test]
fn an_over_budget_snapshot_encodes_within_the_budget() {
    let mut snapshot = base_snapshot();
    thumbnail(&mut snapshot, 0, 1);
    thumbnail(&mut snapshot, 1, 2);
    thumbnail(&mut snapshot, 2, 3);
    let original = snapshot.clone();
    let bytes = encode_snapshot(
        &snapshot_name(),
        &snapshot,
        &test_key(),
        &small_budget(),
        &mut FixedSeedRng::new(5),
    )
    .unwrap();
    assert_eq!(snapshot, original, "encoding must not mutate the caller's payload");
    let decoded =
        decode_snapshot(&snapshot_name(), &test_key(), vault_id(), &bytes, &limits()).unwrap();
    assert!(snapshot_inline_thumbnail_bytes(&decoded) <= TINY_BUDGET);
    assert_eq!(kept_ids(&decoded), vec![root_id(), file_id()]);
}

#[test]
fn the_omitted_thumbnails_are_deterministic() {
    let mut snapshot = base_snapshot();
    thumbnail(&mut snapshot, 0, 1);
    thumbnail(&mut snapshot, 1, 2);
    thumbnail(&mut snapshot, 2, 3);
    let first = encode_snapshot(
        &snapshot_name(),
        &snapshot,
        &test_key(),
        &small_budget(),
        &mut FixedSeedRng::new(5),
    )
    .unwrap();
    snapshot.nodes.reverse();
    let second = encode_snapshot(
        &snapshot_name(),
        &snapshot,
        &test_key(),
        &small_budget(),
        &mut FixedSeedRng::new(5),
    )
    .unwrap();
    let first =
        decode_snapshot(&snapshot_name(), &test_key(), vault_id(), &first, &limits()).unwrap();
    let second =
        decode_snapshot(&snapshot_name(), &test_key(), vault_id(), &second, &limits()).unwrap();
    assert_eq!(kept_ids(&first), kept_ids(&second));
    assert_eq!(kept_ids(&first), vec![root_id(), file_id()]);
}

#[test]
fn a_legacy_snapshot_over_the_budget_still_decodes() {
    let mut snapshot = base_snapshot();
    thumbnail(&mut snapshot, 0, 1);
    thumbnail(&mut snapshot, 1, 2);
    thumbnail(&mut snapshot, 2, 3);
    assert!(snapshot_inline_thumbnail_bytes(&snapshot) > TINY_BUDGET);
    let bytes = seal_snapshot(&snapshot);
    let decoded =
        decode_snapshot(&snapshot_name(), &test_key(), vault_id(), &bytes, &limits()).unwrap();
    assert_eq!(decoded, snapshot);
    assert!(snapshot_inline_thumbnail_bytes(&decoded) > TINY_BUDGET);
}

#[test]
fn change_record_thumbnails_are_budgeted_and_clear_operations_survive() {
    let record = record(
        2,
        1,
        vec![
            VaultOp::ThumbnailSet { node_id: file_id(), inline_thumbnail: Some(vec![1; 4]) },
            VaultOp::ThumbnailSet { node_id: file_id(), inline_thumbnail: Some(vec![2; 4]) },
            VaultOp::NodeUpdated {
                node_id: file_id(),
                patch: types::NodeRecordPatch {
                    inline_thumbnail: Some(Some(vec![3; 4])),
                    ..Default::default()
                },
            },
            VaultOp::ThumbnailSet { node_id: file_id(), inline_thumbnail: None },
        ],
    );
    let name = ChangeRecordName::from_suffix(record.revision, [0x0a, 0x1b, 0x2c, 0x3d]);
    let bytes = encode_change_record(
        &name,
        &record,
        &test_key(),
        KeyVersion(1),
        &small_budget(),
        &mut FixedSeedRng::new(6),
    )
    .unwrap();
    let decoded =
        decode_change_record(&name, &test_key(), KeyVersion(1), vault_id(), &bytes, &limits())
            .unwrap();
    assert!(change_record_inline_thumbnail_bytes(&decoded) <= TINY_BUDGET);
    assert_eq!(decoded.operations.len(), 3);
    assert!(matches!(
        decoded.operations.get(2),
        Some(VaultOp::ThumbnailSet { inline_thumbnail: None, .. })
    ));
}

#[test]
fn a_change_record_keeps_at_least_one_operation() {
    let record = record(
        2,
        1,
        vec![VaultOp::ThumbnailSet { node_id: file_id(), inline_thumbnail: Some(vec![1; 4]) }],
    );
    let name = ChangeRecordName::from_suffix(record.revision, [0x0a, 0x1b, 0x2c, 0x3d]);
    let bytes = encode_change_record(
        &name,
        &record,
        &test_key(),
        KeyVersion(1),
        &options().with_inline_thumbnail_budget(0),
        &mut FixedSeedRng::new(6),
    )
    .unwrap();
    let decoded =
        decode_change_record(&name, &test_key(), KeyVersion(1), vault_id(), &bytes, &limits())
            .unwrap();
    assert_eq!(decoded, record);
}

#[test]
fn the_state_reports_its_inline_thumbnail_bytes() {
    let mut snapshot = base_snapshot();
    thumbnail(&mut snapshot, 0, 1);
    thumbnail(&mut snapshot, 1, 2);
    let state = VaultState::from_snapshot(snapshot).unwrap();
    assert_eq!(state.inline_thumbnail_bytes(), 8);
}
