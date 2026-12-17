# vfs

## Purpose

`vfs` builds an in-memory tree from `types::NodeRecord` values and turns tree edits into `types::VaultOp` values. It decides whether a create, rename, move or delete is legal and returns the operations that describe the change.

It does not apply those operations, persist them, allocate node ids or timestamps, encrypt anything, or talk to a provider. Those belong to `app`.

```mermaid
flowchart LR
    IN["NodeRecord values"] --> V["vfs: build tree, decide legality"]
    V --> OUT["VaultOp values"]
    V -.->|"not here"| X1["apply or persist"]
    V -.->|"not here"| X2["allocate ids or timestamps"]
    V -.->|"not here"| X3["encrypt or talk to a provider"]
    X1 --> APP["app"]
```

## Position in the workspace

`vfs` depends on [`types`](types.md) only (`crates/vfs/Cargo.toml`). It uses `NodeId`, `NodeRecord`, `NodeRecordPatch`, `NodeKind`, `NodeStatus`, `VaultOp`, `ValidateShape` and `ErrorKind` from that crate.

[`app`](app.md) is the only crate that depends on `vfs`. Each file command rebuilds a tree from `Database::nodes()` in `crates/app/src/files/mod.rs::tree`, asks the tree for operations, and commits them with `app::commit::commit_ops` (`crates/app/src/files/mutations.rs`). Because the crate has no I/O, a file command can be tested with plain records and a fixed clock.

[`sync`](sync.md) reads records through [`vault`](vault.md) and lists them through [`provider-api`](provider-api.md); [`ui-nsh`](ui-nsh.md) only receives protocol messages.

```mermaid
flowchart LR
    UI["ui-nsh"] -->|"protocol Command"| APP["app"]
    APP --> DB["Database::nodes()"]
    DB --> TREE["vfs::Tree"]
    TREE -->|"VaultOp values"| COMMIT["app::commit::commit_ops"]
    COMMIT --> VAULT["vault"]
    SYNC["sync"] --> VAULT
    SYNC --> PA["provider-api"]
```

<!-- dependency-graph -->

## Dependency graph

Direct workspace dependencies and dependents, read from the Cargo manifests.

```mermaid
flowchart LR
    types --> vfs
    vfs --> app
    app["app"]
    types["types"]
    vfs["vfs"]
```

## Main types and traits

| Name | Rustdoc | Role |
| --- | --- | --- |
| `Tree` | [`Tree`](../api/vfs/struct.Tree.html) | Immutable tree built from records; answers queries and returns ops for edits. |
| `NewFolder` | [`NewFolder`](../api/vfs/struct.NewFolder.html) | Input for `Tree::create_folder`. |
| `NewFile` | [`NewFile`](../api/vfs/struct.NewFile.html) | Input for `Tree::create_file`, including MIME, size and media metadata. |
| `RenameRequest` | [`RenameRequest`](../api/vfs/struct.RenameRequest.html) | Input for `Tree::rename`: node, new name, modification time. |
| `MoveRequest` | [`MoveRequest`](../api/vfs/struct.MoveRequest.html) | Input for `Tree::move_node`: node, new parent, modification time. |
| `SearchQuery` | [`SearchQuery`](../api/vfs/struct.SearchQuery.html) | Optional name, kind, MIME and status filters, combined with AND. |
| `CreatedNode` | [`CreatedNode`](../api/vfs/struct.CreatedNode.html) | Created id and its operations. |
| `RenamedNode` | [`RenamedNode`](../api/vfs/struct.RenamedNode.html) | Old and new name plus operations. |
| `MovedNode` | [`MovedNode`](../api/vfs/struct.MovedNode.html) | Old and new parent plus operations. |
| `DeletedSubtree` | [`DeletedSubtree`](../api/vfs/struct.DeletedSubtree.html) | Deleted node ids in deletion order plus operations. |
| `NodeSummary` | [`NodeSummary`](../api/vfs/struct.NodeSummary.html) | Read-only row for listings and search; no thumbnail bytes. |
| `Error` | [`Error`](../api/vfs/enum.Error.html) | Copy error enum with a stable code and an `ErrorKind` for each variant. |
| `validate_node_name` | [`validate_node_name`](../api/vfs/fn.validate_node_name.html) | Public name check used before a node is built. |

```mermaid
classDiagram
    class Tree {
        +build(records) Tree
        +create_folder(NewFolder) CreatedNode
        +create_file(NewFile) CreatedNode
        +rename(RenameRequest) RenamedNode
        +move_node(MoveRequest) MovedNode
        +delete_subtree(NodeId) DeletedSubtree
        +search(SearchQuery) Vec
    }
    class CreatedNode {
        +node_id
        +ops
    }
    class RenamedNode {
        +old_name
        +new_name
        +ops
    }
    class MovedNode {
        +old_parent_id
        +new_parent_id
        +ops
    }
    class DeletedSubtree {
        +deleted
        +ops
    }
    class NodeSummary
    Tree --> CreatedNode
    Tree --> RenamedNode
    Tree --> MovedNode
    Tree --> DeletedSubtree
    Tree --> NodeSummary : search / list
```

## How it works

### Building the tree

`Tree::build` takes a `Vec<NodeRecord>` and runs these checks in order:

1. every record passes `ValidateShape` (`InvalidRecord`);
2. node ids are unique (`DuplicateNodeId`);
3. exactly one record has no parent (`MissingRoot`, `MultipleRoots`);
4. that root is a folder (`RootNotFolder`);
5. every referenced parent exists (`MissingParent`);
6. every node is reachable from the root (`Cycle`; this also catches a loop that is detached from the root);
7. no node has two children with the same name (`DuplicateSiblingName`).

The result holds the root id, a `BTreeMap<NodeId, NodeRecord>`, and a `BTreeMap<NodeId, BTreeMap<String, NodeId>>` name index. Both maps are `pub(crate)`, so the tree cannot be edited from outside the crate.

### Reading

- `node`, `nodes`, `len` and `root_id` expose records. Iteration is in `NodeId` order because the map is a `BTreeMap`.
- `path_ids` walks `parent_id` up to the root and reverses the result, so paths start at the root. `path_names` drops the root and returns names only.
- `list_children` requires a folder, returns direct children as `NodeSummary`, and sorts by name then id.
- `search` scans all non-root records, applies `SearchQuery`, and returns summaries sorted by name then id. An empty query matches every non-root node; criteria combine with AND; name and MIME comparisons are case-insensitive.

### Editing

Each method validates the request, builds the operations, and returns a result struct. The tree is not changed.

| Method | Operations | Empty result |
| --- | --- | --- |
| `create_folder` | one `VaultOp::NodeCreated` | never |
| `create_file` | one `VaultOp::NodeCreated` | never |
| `rename` | one `VaultOp::NodeUpdated` with `name` and `modified_at` | renaming to the current name returns no ops |
| `move_node` | `VaultOp::NodeMoved`, then `VaultOp::NodeUpdated` with `modified_at` | moving to the current parent returns no ops |
| `delete_subtree` | one `VaultOp::NodeDeleted` per node, children before parents | never |

The validation order is fixed and covered by tests:

- create: parent exists, parent is a folder, id is unused, name is valid, no sibling holds the name; then `created_at`; then `modified_at`; `create_file` then rejects `NodeStatus::Deleting` and any record that fails `ValidateShape`.
- rename: node exists, node is not the root, name is valid, name differs, parent exists, no sibling holds the new name; then `modified_at`.
- move: node exists, node is not the root, target exists, target is not the node, target is a folder, target is not inside the moved subtree, parent differs; then no sibling holds the name, then `modified_at`.
- delete: node exists, node is not the root.

`delete_subtree` visits children in name order and appends a node after its children, so `deleted` and `ops` follow a post-order traversal.

The diagram shows how records pass the build checks into a `Tree`, and how each edit family produces the `VaultOp` values a caller commits.

```mermaid
flowchart TD
    R["NodeRecord values"] --> V["ValidateShape"]
    V --> I["unique node ids"]
    I --> O["one folder root"]
    O --> P["parents exist"]
    P --> C["reachable from root"]
    C --> N["unique sibling names"]
    N --> T["Tree"]
    T --> E["create_folder / create_file"]
    T --> M["rename / move_node"]
    T --> D["delete_subtree"]
    E --> OP["VaultOp values"]
    M --> OP
    D --> OP
```

## Key design decisions

- **Operations instead of mutation.** A `Tree` is a read model rebuilt from the projection. Returning `VaultOp` keeps the vault the only writer and lets the caller batch or reshape ops before commit. `app` already discards the delete ops and re-emits them after marking files `Deleting` (`crates/app/src/files/mutations.rs::delete`).
- **An empty op list is a successful no-op.** `rename` and `move_node` return `Ok` with `ops: Vec::new()` instead of special error values, and callers check `ops.is_empty()` before committing.
- **Post-order delete.** Children are deleted before parents, so a partial failure never leaves a child whose parent is gone.
- **Name rules live in `types`.** `validate_node_name` wraps `NodeRecordPatch::validate_shape`, so the UI, a build and an edit follow one rule set: non-empty, at most 255 scalars, NFC, no `/`, `\`, NUL or control characters, and not `.` or `..`.
- **Deterministic order.** Every index is a `BTreeMap`, so listings, search results and delete order do not depend on input order or hash seeds.
- **Stable codes, flat error.** `Error` is `Copy`; each variant maps to one string code and one `ErrorKind`; `Display` prints the code.
- **The root is protected.** Rename, move and delete reject the root with `vfs.node.root_protected` before building ops.
- **`#[must_use]`.** Fallible calls cannot be dropped silently; most carry a message naming what was skipped.

```mermaid
flowchart LR
    T["Tree::delete_subtree"] --> O["post-order NodeDeleted ops"]
    O --> A["app discards them"]
    A --> M["marks files Deleting"]
    M --> R["re-emits ops"]
    R --> C["commit_ops"]
    C --> V["vault is the only writer"]
```

## Errors

| Group | Codes | Kind |
| --- | --- | --- |
| Build | `vfs.tree.invalid_record`, `vfs.tree.duplicate_node_id`, `vfs.tree.missing_root`, `vfs.tree.multiple_roots`, `vfs.tree.root_not_folder`, `vfs.tree.missing_parent`, `vfs.tree.cycle`, `vfs.tree.duplicate_sibling_name` | `Integrity` |
| Node lookup | `vfs.node.not_found` | `NotFound` |
| Node conflict | `vfs.node.exists`, `vfs.name.duplicate` | `Conflict` |
| Invalid node | `vfs.node.invalid` | `Integrity` |
| Root | `vfs.node.root_protected` | `Bug` |
| Parent | `vfs.parent.not_folder` | `Bug` |
| Move | `vfs.move.into_self`, `vfs.move.into_descendant` | `Bug` |
| Name | `vfs.name.invalid` | `Integrity` |
| Timestamp | `vfs.timestamp.invalid`, `vfs.timestamp.before_creation` | `Integrity` |

Production callers do not branch on variants. `app` wraps the error as `AppError::Vfs`, forwards `code()` and `kind()` into `ErrorDto`, and `ui-nsh` shows the kind hint plus the code. Tests pin each code to its kind with `crates/vfs/tests/fixtures/error_kinds.txt`. See [Error model](../concepts/error-model.md).

```mermaid
flowchart TD
    E["vfs::Error: Copy, code + kind"] --> B["build errors"]
    E --> N["node / conflict errors"]
    E --> M["root / parent / move errors"]
    E --> T["name / timestamp errors"]
    B --> I["Integrity"]
    T --> I
    N --> K["NotFound or Conflict"]
    M --> G["Bug"]
    I --> UI["app wraps as AppError::Vfs; ui-nsh shows kind hint + code"]
    K --> UI
    G --> UI
```

## Configuration and features

None. `vfs` has no Cargo features and reads no configuration. Its limits come from `types`: names are capped at 255 scalars, must be NFC, and timestamps must fall in `0..=32_503_680_000_000` ms. Timestamps arrive in the requests; the crate never reads a clock. `crates/vfs/Cargo.toml` declares one dependency and `proptest` as a dev-dependency.

```mermaid
flowchart TD
    T["types"] --> N["node name: 1..=255 scalars, NFC, no path separators"]
    T --> TS["Timestamp range"]
    REQ["RenameRequest / MoveRequest / NewFile"] --> TS
    CFG["Cargo features and configuration"] -.->|"none"| V["vfs"]
```

## Testing

Run `cargo nextest run -p vfs`.

- `crates/vfs/tests/support/mod.rs` builds records with `id`, `ts`, `folder`, `file` and `root`.
- `tests/tree_model.rs` covers build failures, iteration order and paths; `create.rs`, `rename.rs`, `move.rs` and `delete.rs` cover edits, op shape and validation order; `query.rs` covers listings and every filter.
- `tests/name_rules.rs` reads `tests/fixtures/name_rules.txt`. `tests/error_catalog.rs` reads `tests/fixtures/error_kinds.txt` and checks `Error::ALL` against it, including its size, unique codes and `Display`.
- `tests/property.rs` generates random trees and checks that accepted moves keep the subtree and all other parents, that rejected moves change nothing, and that a delete emits exactly the subtree in a post-order that places children before parents and orders siblings by name.

See [Testing approach](../concepts/testing.md).

```mermaid
flowchart LR
    S["tests/support/mod.rs"] --> H["record builders: id, ts, folder, file, root"]
    H --> M["tree_model.rs: build, order, paths"]
    H --> E["create / rename / move / delete.rs: ops and validation order"]
    H --> Q["query.rs: listings and filters"]
    H --> N["name_rules.rs + fixture"]
    H --> C["error_catalog.rs + fixture"]
    H --> P["property.rs: random trees"]
```

## Gotchas

- `Tree::is_empty()` is always false. `build` rejects a tree without a root, so at least one record exists.
- A loop detached from the root is reported as `Cycle`, not `MissingParent`. Reachability is the check that catches it.
- `search` and `list_children` have no production caller today. `app` lists folders and searches with SQLite queries against the projection (`crates/app/src/queries/mod.rs`); the `vfs` helpers are covered by tests only.
- Sibling uniqueness is exact string equality after NFC. `A.txt` and `a.txt` can be siblings, which a case-insensitive filesystem cannot represent.
- `path_ids` includes the root; `path_names` omits it. Paths from the two functions differ in length by one.
- Renaming to the current name or moving to the current parent returns before `modified_at` is validated, so an invalid timestamp is ignored in that case.
- `rename` and `move_node` require `modified_at` from the caller. There is no default and no clock.
- `create_file` accepts `NodeStatus::Pending` without `stored_size_bytes`; the record rules allow it. `create_folder` always writes `NodeStatus::Complete` and no MIME type.
- Ops are proposals. Applying them is the caller's job; the tree keeps no history and no pending state.

```mermaid
flowchart LR
    A["is_empty()"] --> A1["always false: build requires a root"]
    B["detached loop"] --> B1["reported as Cycle, not MissingParent"]
    C["same name or same parent"] --> C1["returns early; modified_at is not validated"]
    D["sibling uniqueness is exact NFC"] --> D1["A.txt and a.txt can coexist"]
    E["path_ids vs path_names"] --> E1["lengths differ by one"]
```
