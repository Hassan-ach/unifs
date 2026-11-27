#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::needless_range_loop
)]

mod support;

use std::collections::BTreeSet;

use proptest::prelude::*;
use support::{file, folder, id};
use unifs_types::{NodeId, NodeKind, VaultOp};
use unifs_vfs::{Error, MoveRequest, Tree};

fn arbitrary_tree() -> impl Strategy<Value = Tree> {
    prop::collection::vec(any::<u8>(), 1..24).prop_map(|bytes| {
        let count = bytes.len();
        let mut parents = Vec::with_capacity(count);
        parents.push(None);
        for index in 1..count {
            let parent = usize::from(bytes[index]) % index;
            parents.push(Some(parent));
        }
        let mut has_children = vec![false; count];
        for parent in parents.iter().skip(1).flatten() {
            has_children[*parent] = true;
        }
        let records = (0..count)
            .map(|index| {
                let parent_id = parents[index].map(|parent| id(parent as u128 + 1));
                let is_folder =
                    index == 0 || has_children[index] || usize::from(bytes[index]) % 3 == 0;
                if is_folder {
                    folder(id(index as u128 + 1), parent_id, &format!("n{index}"))
                } else {
                    file(id(index as u128 + 1), parent_id, &format!("n{index}"))
                }
            })
            .collect();
        Tree::build(records).unwrap()
    })
}

fn all_ids(tree: &Tree) -> Vec<NodeId> {
    tree.nodes().map(|node| node.node_id).collect()
}

fn subtree_of(tree: &Tree, node_id: NodeId) -> BTreeSet<NodeId> {
    tree.nodes()
        .map(|node| node.node_id)
        .filter(|candidate| tree.path_ids(*candidate).unwrap().contains(&node_id))
        .collect()
}

fn apply_move(tree: &Tree, node_id: NodeId, parent_id: NodeId) -> Tree {
    let mut records: Vec<_> = tree.nodes().cloned().collect();
    for record in &mut records {
        if record.node_id == node_id {
            record.parent_id = Some(parent_id);
        }
    }
    Tree::build(records).unwrap()
}

fn apply_delete(tree: &Tree, removed: &BTreeSet<NodeId>) -> Tree {
    let records = tree.nodes().filter(|node| !removed.contains(&node.node_id)).cloned().collect();
    Tree::build(records).unwrap()
}

proptest! {
    #[test]
    fn accepted_moves_preserve_the_subtree_and_parents(tree in arbitrary_tree(), first in 0usize..24, second in 0usize..24) {
        let ids = all_ids(&tree);
        let node_id = ids[first % ids.len()];
        let target_id = ids[second % ids.len()];
        let before_subtree = subtree_of(&tree, node_id);
        let before_parents: Vec<_> = tree.nodes().map(|n| (n.node_id, n.parent_id)).collect();

        let request = MoveRequest {
            node_id,
            new_parent_id: target_id,
            modified_at: unifs_types::Timestamp { unix_ms: 2_000 },
        };
        let result = tree.move_node(request);

        let target = tree.node(target_id).unwrap();
        if node_id == tree.root_id() {
            prop_assert_eq!(result.unwrap_err(), Error::RootProtected);
        } else if target_id == node_id {
            prop_assert_eq!(result.unwrap_err(), Error::MoveIntoSelf);
        } else if target.kind != NodeKind::Folder {
            prop_assert_eq!(result.unwrap_err(), Error::ParentNotFolder);
        } else if tree.path_ids(target_id).unwrap().contains(&node_id) {
            prop_assert_eq!(result.unwrap_err(), Error::MoveIntoDescendant);
        } else {
            let moved = result.unwrap();
            if tree.node(node_id).unwrap().parent_id == Some(target_id) {
                prop_assert!(moved.ops.is_empty());
            } else {
                prop_assert_eq!(moved.ops.len(), 2);
                prop_assert_eq!(subtree_of(&tree, node_id), before_subtree.clone());
                let after = apply_move(&tree, node_id, target_id);
                prop_assert_eq!(after.node(node_id).unwrap().parent_id, Some(target_id));
                prop_assert_eq!(after.len(), tree.len());
                prop_assert_eq!(after.root_id(), tree.root_id());
                prop_assert_eq!(subtree_of(&after, node_id), before_subtree);
                for (id, parent) in before_parents {
                    if id != node_id {
                        prop_assert_eq!(after.node(id).unwrap().parent_id, parent);
                    }
                }
                match &moved.ops[0] {
                    VaultOp::NodeMoved { node_id: moved_id, new_parent_id } => {
                        prop_assert_eq!(*moved_id, node_id);
                        prop_assert_eq!(*new_parent_id, target_id);
                    }
                    other => prop_assert!(false, "unexpected op {:?}", other),
                }
            }
        }
    }

    #[test]
    fn rejected_moves_leave_the_tree_unchanged(tree in arbitrary_tree(), first in 0usize..24) {
        let ids = all_ids(&tree);
        let node_id = ids[first % ids.len()];
        let target_id = node_id;
        let before: Vec<_> = tree.nodes().map(|n| (n.node_id, n.parent_id, n.name.clone())).collect();
        let request = MoveRequest {
            node_id,
            new_parent_id: target_id,
            modified_at: unifs_types::Timestamp { unix_ms: 2_000 },
        };
        let expected = if node_id == tree.root_id() {
            Error::RootProtected
        } else {
            Error::MoveIntoSelf
        };
        prop_assert_eq!(tree.move_node(request).unwrap_err(), expected);
        let after: Vec<_> = tree.nodes().map(|n| (n.node_id, n.parent_id, n.name.clone())).collect();
        prop_assert_eq!(before, after);
    }

    #[test]
    fn delete_emits_exactly_the_subtree_in_post_order(tree in arbitrary_tree(), chosen in 0usize..24) {
        let ids = all_ids(&tree);
        let node_id = ids[chosen % ids.len()];
        let subtree = subtree_of(&tree, node_id);
        let result = tree.delete_subtree(node_id);

        if node_id == tree.root_id() {
            prop_assert_eq!(result.unwrap_err(), Error::RootProtected);
        } else {
            let deleted = result.unwrap();
            prop_assert_eq!(deleted.deleted.len(), subtree.len());
            prop_assert_eq!(deleted.deleted.iter().copied().collect::<BTreeSet<_>>(), subtree.clone());
            prop_assert_eq!(deleted.ops.len(), deleted.deleted.len());

            let mut position = std::collections::BTreeMap::new();
            for (index, id) in deleted.deleted.iter().enumerate() {
                position.insert(*id, index);
            }
            for id in &deleted.deleted {
                let node = tree.node(*id).unwrap();
                if let Some(parent_id) = node.parent_id {
                    if subtree.contains(&parent_id) {
                        prop_assert!(position[&parent_id] > position[id]);
                    }
                }
            }
            for left in &deleted.deleted {
                for right in &deleted.deleted {
                    let left_node = tree.node(*left).unwrap();
                    let right_node = tree.node(*right).unwrap();
                    if left_node.parent_id == right_node.parent_id
                        && left_node.name < right_node.name
                    {
                        prop_assert!(position[left] < position[right]);
                    }
                }
            }
            for (op, expected) in deleted.ops.iter().zip(deleted.deleted.iter()) {
                match op {
                    VaultOp::NodeDeleted { node_id } => prop_assert_eq!(node_id, expected),
                    other => prop_assert!(false, "unexpected op {:?}", other),
                }
            }

            let remaining = apply_delete(&tree, &subtree);
            prop_assert_eq!(remaining.len(), tree.len() - subtree.len());
            prop_assert_eq!(remaining.root_id(), tree.root_id());
            prop_assert_eq!(
                all_ids(&remaining).into_iter().collect::<BTreeSet<_>>(),
                all_ids(&tree).into_iter().filter(|id| !subtree.contains(id)).collect::<BTreeSet<_>>()
            );
        }
    }
}
