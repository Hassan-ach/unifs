#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use std::collections::{BTreeSet, HashSet};

use proptest::prelude::*;

use unifs_provider_api::ObjectInfo;
use unifs_sync::{
    change_record_candidate, next_free_name, plan_orphan_scan, rebase, select_revision_winner,
};
use unifs_types::{NodeId, ProviderObjectId, VaultOp};

use support::{
    change_object, create_file, file, folder, object, revision, state, timestamp, update_name,
    winner,
};

fn candidates(rows: &[(i64, u32, u64)]) -> Vec<unifs_sync::RevisionCandidate> {
    rows.iter()
        .enumerate()
        .map(|(index, (created, suffix, _))| {
            change_record_candidate(&change_object(
                3,
                &format!("{suffix:08x}"),
                *created,
                &format!("object-{index}-{suffix}"),
            ))
            .unwrap()
        })
        .collect()
}

fn permuted<T: Clone>(items: &[T], seed: u64) -> Vec<T> {
    let mut keyed: Vec<(u64, T)> = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let key = seed.wrapping_add((index as u64).wrapping_mul(6364136223846793005));
            (key, item.clone())
        })
        .collect();
    keyed.sort_by_key(|(key, _)| *key);
    keyed.into_iter().map(|(_, item)| item).collect()
}

proptest! {
    #[test]
    fn the_revision_winner_is_independent_of_listing_order(
        rows in prop::collection::vec((any::<i64>(), any::<u32>(), any::<u64>()), 1..10),
        seed in any::<u64>(),
    ) {
        let ordered = candidates(&rows);
        let first = select_revision_winner(&ordered, revision(3)).unwrap();
        let second = select_revision_winner(&permuted(&ordered, seed), revision(3)).unwrap();
        prop_assert_eq!(first.name, second.name);
        prop_assert_eq!(first.object.provider_object_id, second.object.provider_object_id);
    }

    #[test]
    fn a_free_suffixed_name_is_never_taken_and_keeps_its_extension(
        stem in "[a-z]{1,18}",
        extension in proptest::option::of("[a-z]{1,5}"),
        taken_count in 0usize..6,
    ) {
        let base = match &extension {
            Some(extension) => format!("{stem}.{extension}"),
            None => stem.clone(),
        };
        let taken: BTreeSet<String> = (2..=taken_count as u32 + 1)
            .map(|ordinal| unifs_sync::suffixed_name(&base, ordinal).unwrap())
            .collect();
        let chosen = next_free_name(&base, |candidate| taken.contains(candidate)).unwrap();
        prop_assert!(!taken.contains(&chosen));
        prop_assert_ne!(&chosen, &base);
        if let Some(extension) = &extension {
            let expected_extension = format!(".{}", extension);
            prop_assert!(chosen.ends_with(&expected_extension));
        }
        prop_assert!(chosen.chars().count() <= 255);
    }

    #[test]
    fn disjoint_rebased_creates_are_independent_of_local_order(
        count in 1usize..8,
        seed in any::<u64>(),
    ) {
        let local: Vec<VaultOp> = (0..count)
            .map(|index| create_file(100 + index as u128, 10, &format!("file-{index}.txt")))
            .collect();
        let remote = vec![update_name(60, "remote.txt")];
        let nodes = vec![
            folder(1, None, "root"),
            folder(10, Some(1), "docs"),
            file(60, Some(1), "remote.txt"),
        ];
        let first = rebase(&local, &winner(remote.clone()), &state(nodes.clone())).unwrap();
        let second = rebase(&permuted(&local, seed), &winner(remote), &state(nodes)).unwrap();
        prop_assert!(first.is_mergeable());
        prop_assert!(second.is_mergeable());
        let ids = |plan: &unifs_sync::RebasePlan| -> BTreeSet<NodeId> {
            plan.operations
                .iter()
                .filter_map(|operation| match operation {
                    VaultOp::NodeCreated { record } => Some(record.node_id),
                    _ => None,
                })
                .collect()
        };
        prop_assert_eq!(ids(&first), ids(&second));
        prop_assert_eq!(first.operations.len(), second.operations.len());
    }

    #[test]
    fn the_orphan_plan_is_independent_of_listing_order(
        rows in prop::collection::vec((any::<i64>(), any::<u16>(), any::<bool>()), 0..10),
        seed in any::<u64>(),
    ) {
        let listed: Vec<ObjectInfo> = rows
            .iter()
            .enumerate()
            .map(|(index, (created, name_seed, referenced))| {
                let mut info = object(&format!("name-{name_seed}-{index}"), *created, &format!("id-{name_seed}-{index}"));
                if *referenced {
                    info.provider_object_id = format!("ref-{name_seed}-{index}").into_bytes();
                }
                info
            })
            .collect();
        let referenced: HashSet<ProviderObjectId> = listed
            .iter()
            .filter_map(|info| ProviderObjectId::parse_bytes(&info.provider_object_id).ok())
            .filter(|id| id.as_str().starts_with("ref-"))
            .collect();
        let first = plan_orphan_scan(&listed, &referenced, timestamp(10_000), 5_000);
        let second = plan_orphan_scan(&permuted(&listed, seed), &referenced, timestamp(10_000), 5_000);
        let ids = |plan: &unifs_sync::OrphanPlan| -> BTreeSet<Vec<u8>> {
            plan.candidates.iter().map(|candidate| candidate.object.provider_object_id.clone()).collect()
        };
        prop_assert_eq!(ids(&first), ids(&second));
        prop_assert_eq!(first.candidates.len(), second.candidates.len());
        prop_assert_eq!(first.deferred.len(), second.deferred.len());
    }
}
