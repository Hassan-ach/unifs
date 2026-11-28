# unifs-vfs

Crate specification for the pure virtual tree operations that produce vault operations. Companion to technical-spec.md sections 3.1, 3.2, 4.1, 4.3, 9.1, 10.2, 11.2, 14 and 17 phase 5, and to blueprint.md sections 3.7, 7.1, 7.2, 10.2 and 17.1. The behavior of a stored node is defined by specs/unifs-types.md; this crate decides only whether a requested virtual tree change is legal and which vault operations express it.

---

## 1. Purpose and boundaries

### 1.1 What this crate does

- Builds an immutable in-memory tree from the current projected node records and rejects a tree that violates the structural invariants: one root, a folder root, resolvable parents, no cycles, and unique sibling names.
- Validates caller-supplied node names against the rule in specs/unifs-types.md section 5.6 and enforces sibling-name uniqueness on create, rename and move.
- Produces ordered lists of `VaultOp` values for creating a folder, creating a file, renaming a node, moving a node and deleting a subtree.
- Enforces root protection: the root cannot be renamed, moved or deleted.
- Prevents move cycles: a node cannot move into itself or into one of its descendants.
- Deletes a whole subtree as one request and returns the deletion order.
- Lists the direct children of a folder and searches node metadata with deterministic ordering.
- Returns typed summaries for listing and search, and typed mutation results that pair the affected identifiers with the emitted operations.
- Never panics on caller input. Every rejected request returns a stable error code and one of the nine error kinds from technical-spec.md section 4.3.

### 1.2 What this crate must never do

- Perform any I/O: no network, filesystem, database, provider, credential store, clock or randomness (technical-spec.md 3.1, 4.1).
- Generate identifiers, timestamps, keys, hashes, thumbnails or file metadata. Callers supply every value that appears in a node record.
- Apply vault operations to a projection, replay a change record, rebuild the database, or own the write journal. Those belong to `unifs-db` and `unifs-vault` (technical-spec.md 8, 9).
- Decide placement, part layout, upload, download, encryption, integrity or retry behavior (technical-spec.md 8.3, 10, 11).
- Delete cloud objects. `delete_subtree` emits the node removals; the storage delete pipeline removes the parts and cloud objects (technical-spec.md 10.6).
- Resolve synchronization conflicts or append numeric name suffixes. Name collisions are reported; rebase owns suffixing (technical-spec.md 11.2, 16 item 8).
- Serialize vault payloads, log events, or put node names into error context (technical-spec.md 4.4, 8.2).
- Use `unsafe`, or `unwrap`, `expect`, or `panic` outside tests (technical-spec.md 4.1; AGENTS.md).

### 1.3 Deletion scope

Blueprint.md 3.7 and 15 define delete as permanent with no recycle bin, and blueprint.md 10.6 and technical-spec.md 10.6 define a folder delete as deleting everything beneath it. This crate expresses that intent only as one removal operation for every node in the subtree. Making the file disappear from the tree and freeing its storage are separate journaled steps in `unifs-storage` and `unifs-db`.

---

## 2. Place in the workspace

### 2.1 Dependencies

| Direction | Crate | What crosses the boundary |
| --- | --- | --- |
| Depends on | `unifs-types` | `NodeId`, `NodeRecord`, `NodeRecordPatch`, `NodeKind`, `NodeStatus`, `VaultOp`, `Timestamp`, `ValidateShape`, and the shared error kinds |
| Dev-depends on | `proptest` | Move, delete and name properties (technical-spec.md 3.3, 14) |
| Depended on by | `unifs-app` | Builds a tree from the current projection, turns a user request into vault operations, and drives sync |
| Depended on by | `unifs-sync` | Checks the legality of rebased create, rename, move and delete operations before committing |
| Depended on by | `unifs-db` tests | Uses the same tree model as an oracle for apply and rebuild tests |
| Must not be depended on by | `unifs-ui-*` | The UI receives protocol DTOs, not engine types (technical-spec.md 3.2) |

The crate has no workspace edge other than `unifs-types`. It does not depend on `unifs-db`, `unifs-storage`, `unifs-crypto`, `unifs-provider-api`, or any provider implementation.

### 2.2 Parent document sections

| Section | Role in this specification |
| --- | --- |
| technical-spec.md 3.1, 3.2 | Crate row, dependency direction, engine isolation |
| technical-spec.md 4.1, 4.3 | Purity, no panics, one error enum with stable kinds |
| technical-spec.md 9.1, 9.2 | Node columns, parent reference, rebuildable projection |
| technical-spec.md 10.2, 10.6 | Create during upload, subtree delete intent |
| technical-spec.md 11.2, 16 item 8 | Same-name handling during rebase |
| technical-spec.md 14, 17 phase 5 | Test layers and first tests |
| blueprint.md 3.7, 7.1, 7.2 | Virtual tree behavior, node fields, names exist only virtually |
| blueprint.md 10.2 | The vault is authoritative; the tree is a projection |
| specs/unifs-types.md 4.5, 5.6, 5.12 | Identity types, node name rule, `VaultOp` payloads |

Out of scope here: part records, placement, upload, download, sync revision arithmetic, compaction, UI path strings, and provider object naming.

---

## 3. Vocabulary

| Term | Meaning |
| --- | --- |
| Projection | The current node records rebuilt from the vault snapshot and change records; the only tree input this crate accepts. |
| Tree | An immutable, validated snapshot of the projection held for the duration of one request batch. |
| Root | The single node whose parent is absent. It is always a folder. |
| Node | One file or folder record in the tree. |
| Sibling | Two nodes with the same parent. |
| Name | The node-local display text. It is not a cloud object name and never travels to a provider. |
| Path | The ordered chain of node identifiers from the root to a node. It is not a slash-joined string. |
| Subtree | A node plus every descendant reachable through parent references. |
| Mutation result | The identifiers and old values affected by a request, paired with the ordered vault operations the caller should commit. |
| Summary | A read-only metadata view of one node used by listing and search. |
| Operation batch | The ordered `VaultOp` list returned by a mutation. The caller appends it to one change record. |

---

## 4. Public contract

All operations are pure. Inputs are borrowed or owned values; no operation mutates the tree. Errors are the crate error type in section 7. No operation performs I/O or reads a clock.

### 4.1 Tree construction and access

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| build | Node records | Tree | — | Section 6.1. Records are stored unchanged. Ordering is deterministic | tree errors in section 7 |
| root id | Tree | Root identifier | Tree is built | Always present | — |
| node | Identifier | Optional node record | — | None when absent | — |
| nodes | — | Iterator of node records | — | Ascending node identifier order | — |
| node count | — | Count | — | Number of nodes including the root | — |
| is empty | — | Boolean | Tree is built | Always false, because a built tree has a root | — |
| path ids | Identifier | Identifier list | — | Root first, requested node last. Root path is one identifier | node.not_found |
| path names | Identifier | Name list | — | Ancestor names below the root, requested node last. Root path is empty | node.not_found |
| validate name | Text | Success | — | The shared node-name rule holds | name.invalid |

### 4.2 Mutations

Every mutation returns a result even when the operation is a legal no-op; a no-op carries an empty operation batch.

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| create folder | New folder request | Created node result | Parent exists and is a folder; identifier is unused; name valid and unique among siblings | One `NodeCreated` for a folder record | node.not_found, node.exists, parent.not_folder, name.invalid, name.duplicate, timestamp.invalid, node.invalid |
| create file | New file request | Created node result | Same as folder, and the file record passes the types shape rule | One `NodeCreated` for a file record | same as folder |
| rename | Rename request | Renamed node result | Node exists and is not the root; name valid and unique among siblings; timestamp valid | One `NodeUpdated` with the new name and modification time, or an empty batch when the name is unchanged | node.not_found, node.root_protected, name.invalid, name.duplicate, timestamp.invalid, timestamp.before_creation |
| move | Move request | Moved node result | Node exists and is not the root; target parent exists and is a folder; target is neither the node nor a descendant; name unique in the target; timestamp valid | `NodeMoved` followed by `NodeUpdated` with the modification time, or an empty batch when the parent is unchanged | node.not_found, node.root_protected, move.into_self, parent.not_folder, move.into_descendant, name.duplicate, timestamp.invalid, timestamp.before_creation |
| delete subtree | Identifier | Deleted subtree result | Node exists and is not the root | One `NodeDeleted` per node in the subtree, in section 6.5 order | node.not_found, node.root_protected |

### 4.3 Queries

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| list children | Identifier | Summary list | Node exists and is a folder | Direct children only, ordered by section 5.6 | node.not_found, parent.not_folder |
| search | Search query | Summary list | — | Every non-root node matching all present criteria, ordered by section 5.6 | — |

---

## 5. Data

### 5.1 Node records and requests

The tree stores the complete `NodeRecord` values supplied by the caller. The crate never edits fields other than the ones named by the request. New folder and new file requests carry every field needed to build a valid record:

- Identity and placement: node identifier, parent identifier, name.
- Times: creation time and modification time as supplied by the caller.
- File metadata: MIME type, plaintext size, stored size, encryption mode, key version, provider hash, application hash, status, media metadata.
- Folder records carry Complete status, no MIME type, no sizes, no hashes, no media metadata and no thumbnail; they still carry the caller's encryption mode and key version because the shared record type requires them.

Thumbnails are not created or changed here. New records have no inline thumbnail, and listing/search summaries omit thumbnail bytes.

### 5.2 Name rule

A name is accepted exactly when it satisfies specs/unifs-types.md section 5.6:

- Between 1 and 255 Unicode scalar values inclusive.
- Not the single text `.` and not the single text `..`.
- No path separator, NUL or control character.
- Unicode NFC.

This crate adds no second rule. The virtual tree is addressed by identifiers and paths are sequences, but a name containing a separator or control character is rejected at the shared boundary. Validation is delegated to the shared node-name rule so the two crates cannot drift.

### 5.3 Path rule

A path is the chain of node identifiers from the root to a node. The root path contains the root identifier and an empty name list. A child path appends the child identifier and the child name to its parent path. Display code may join names for presentation, but no operation in this crate parses or produces a separator-joined path.

### 5.4 Root rule

- A built tree has exactly one root.
- The root is a folder.
- The root has no parent.
- The root cannot be renamed, moved or deleted.
- Listing the root returns its direct children; search never returns the root itself.
- The root name is validated like any other name but is not part of a non-root path.

### 5.5 Tree invariants

A tree is accepted only when all of the following hold:

1. Every record passes the shared node shape rule.
2. Node identifiers are unique.
3. Exactly one node has no parent.
4. The parentless node is a folder.
5. Every parent identifier resolves to a node in the input.
6. Every node is reachable from the root, which forbids cycles and detached components.
7. Two children of the same parent never share a name.

Different parents may reuse a name.

### 5.6 Ordering

Deterministic ordering is part of the contract:

| Output | Order |
| --- | --- |
| Node iterator | Ascending node identifier wire order |
| Path | Root first, requested node last |
| Child list | Ascending name, then ascending node identifier |
| Search result | Ascending name, then ascending node identifier |
| Subtree deletion | Post-order: every child subtree before its parent; siblings in ascending name order |

Name comparison uses the standard text ordering of the shared string type. Node identifier comparison uses the shared identifier ordering.

### 5.7 Caller-supplied identity and time

Identifiers, creation times and modification times come from the caller. This crate generates none. A new file or folder requires its identifier to be unused. Modification times must pass the shared timestamp bounds and must not precede the node creation time. Renaming or moving does not require the modification time to increase, so a retried or rebased operation stays expressible.

---

## 6. Behavior

### 6.1 Tree build

Validation runs in this order and the first failure wins:

1. Shared node shape validation for each record, in input order.
2. Duplicate node identifiers.
3. Count of parentless nodes: zero, more than one, or one.
4. Root kind must be a folder.
5. Every parent reference must resolve.
6. Reachability from the root must cover every node.
7. Sibling-name uniqueness, in ascending name order per parent.

The tree keeps records unchanged. The iterator over nodes is ordered by identifier. A failed build returns no tree.

### 6.2 Create

1. Resolve the parent; absence is node.not_found.
2. Reject a parent that is a file with parent.not_folder.
3. Reject an identifier already present with node.exists.
4. Validate the name with the shared rule; failure is name.invalid.
5. Reject a sibling with the same name with name.duplicate.
6. Validate the timestamp relation and the complete record shape.
7. Emit exactly one `NodeCreated` carrying the new record.

Creating a root is impossible because every request names an existing parent; a second parentless node cannot be expressed.

### 6.3 Rename

1. Resolve the node; absence is node.not_found.
2. Reject the root with node.root_protected.
3. Validate the new name.
4. When the new name equals the current name, return the old and new name with an empty batch.
5. Reject a different sibling that already holds the new name with name.duplicate.
6. Validate the modification time.
7. Emit one `NodeUpdated` whose patch carries the new name and the modification time.

The node identifier, parent and kind never change in a rename.

### 6.4 Move

1. Resolve the node; absence is node.not_found.
2. Reject the root with node.root_protected.
3. Resolve the target parent; absence is node.not_found.
4. Reject the node itself as the target with move.into_self.
5. Reject a target parent that is a file with parent.not_folder.
6. Reject a target inside the node's subtree with move.into_descendant. Descendant detection walks the target's ancestor chain to the root.
7. When the target equals the current parent, return the old and new parent with an empty batch.
8. Reject a child of the target that already holds the moved node's name with name.duplicate.
9. Validate the modification time.
10. Emit `NodeMoved` first and `NodeUpdated` with the modification time second.

The moved node keeps its identifier, name and kind. Its descendants move with it because only the moved node's parent reference changes.

### 6.5 Delete subtree

1. Resolve the node; absence is node.not_found.
2. Reject the root with node.root_protected.
3. Walk the subtree without recursion, visiting siblings in ascending name order.
4. Emit one `NodeDeleted` per node in post-order: every descendant before its parent.
5. Return the deleted identifiers in the same order as the emitted operations.

Deleting a leaf emits one operation. Deleting a folder removes its entire subtree from the virtual tree. Part and cloud-object deletion remain outside this crate.

### 6.6 List children

1. Resolve the node; absence is node.not_found.
2. Reject a file with parent.not_folder.
3. Return a summary for every direct child, ordered as section 5.6.
4. The root is never included; listing the root returns its children.

### 6.7 Search

A search query has four optional criteria: name contains, kind, MIME type, and status. Present criteria are combined with logical AND. An empty query matches every non-root node.

- Name matching is case-insensitive substring matching.
- MIME matching is case-insensitive equality.
- Kind and status match exactly.
- A node without a MIME type matches only an absent MIME criterion.
- The root is never returned.
- Results are ordered as section 5.6.

### 6.8 Legal no-ops

Renaming a node to its current name and moving a node to its current parent are successful no-ops. They emit no operations and change no timestamps. A caller can therefore retry a rebased request without generating a redundant revision entry.

### 6.9 Emitted operation shapes

| Request | Operation list |
| --- | --- |
| Create folder or file | `NodeCreated` with the complete new record |
| Rename | `NodeUpdated` with a patch carrying name and modification time |
| Move | `NodeMoved` with the target parent, then `NodeUpdated` with the modification time |
| Delete subtree | `NodeDeleted` per node in section 6.5 order |

No other `VaultOp` variant is produced. The caller is responsible for putting the batch into a non-empty change record and for applying it to the projection.

### 6.10 Failure discipline

Every failure path returns an error value. No caller-controlled identifier, name, timestamp, record or query can cause a panic, an unwrap, an index operation outside a checked bound, or unbounded recursion. Subtree traversal uses an explicit work list.

---

## 7. Errors

One error type belongs to this crate. It implements the standard display and error traits directly and exposes a stable code and a stable kind. It carries no node name, no free-form text and no secrets. The catalog is closed.

| Code | Kind | Cause |
| --- | --- | --- |
| vfs.tree.invalid_record | Integrity | A supplied node record fails the shared shape rule |
| vfs.tree.duplicate_node_id | Integrity | The same node identifier appears twice |
| vfs.tree.missing_root | Integrity | No parentless node |
| vfs.tree.multiple_roots | Integrity | More than one parentless node |
| vfs.tree.root_not_folder | Integrity | The parentless node is a file |
| vfs.tree.missing_parent | Integrity | A parent identifier does not resolve |
| vfs.tree.cycle | Integrity | A node is unreachable from the root |
| vfs.tree.duplicate_sibling_name | Integrity | The input projection already has two same-named siblings |
| vfs.node.not_found | NotFound | The requested node or parent is absent |
| vfs.node.exists | Conflict | A create request reuses a live node identifier |
| vfs.node.invalid | Integrity | The complete new record fails the shared shape rule |
| vfs.node.root_protected | Bug | Rename, move or delete targets the root |
| vfs.parent.not_folder | Bug | A create, move or list target is a file |
| vfs.move.into_self | Bug | A move targets the moved node |
| vfs.move.into_descendant | Bug | A move targets a node inside the moved subtree |
| vfs.name.invalid | Integrity | The name fails the shared name rule |
| vfs.name.duplicate | Conflict | A sibling already holds the requested name |
| vfs.timestamp.invalid | Integrity | A timestamp is outside the shared accepted range |
| vfs.timestamp.before_creation | Integrity | A modification time precedes the node creation time |

Builder failures are Integrity because the projection came from untrusted decoded vault data. Missing targets are NotFound and are not retried as a transient condition. Name and identifier collisions are Conflict so the caller can choose a different name or identifier. Requests that should have been refused by the caller before reaching the engine, such as protecting the root or listing a file's children, are Bug, consistent with technical-spec.md 4.3.

---

## 8. Determinism, purity and privacy

- The same tree and request always produce the same result and the same operation order.
- No randomness, clock, locale, filesystem, network, database or provider is read.
- Node names are local metadata and may appear in summaries, but never in errors or logs from this crate. This crate emits no log events.
- The crate holds no state beyond the immutable tree value and no global registry.
- A tree can be cloned and shared; mutations do not modify the original.

---

## 9. External crates

| Crate | Role | Source |
| --- | --- | --- |
| `unifs-types` | Node records, identifiers, timestamps, statuses, vault operations, shared validation | technical-spec.md 3.1, 3.3 |
| `proptest` | Dev-dependency for move, delete and name properties | technical-spec.md 3.3, 14 |

No `serde`, `thiserror`, `uuid`, `time`, `unicode-normalization`, `tracing`, async runtime or provider crate is added. Name and record validation reuse `unifs-types` so the NFC and scalar-count rule stays single-sourced. The error type implements the standard display and error traits directly, which satisfies technical-spec.md 4.3 without a new crate edge and follows the dependency instruction in AGENTS.md.

---

## 10. Test plan

Each micro-feature begins with a failing test whose failure reason is verified, then the smallest implementation, then refactoring with the suite green. Layers follow technical-spec.md 14.

| # | Name | Sections | Layer | Key cases including edges and failures |
| --- | --- | --- | --- | --- |
| 1 | tree_build | 5.5, 6.1 | unit | Empty input; one root; two roots; file root; duplicate identifier; missing parent; detached cycle; duplicate sibling name; same name under different parents; invalid record shape; node iterator order |
| 2 | name_rules | 5.2, 6.2 | unit, fixtures | Empty; one scalar; 255 scalars; 256 scalars; `.`; `..`; decomposed accent; NFC accent; slash, backslash, NUL and tab rejected |
| 3 | paths_and_accessors | 4.1, 5.3 | unit | Root path; nested path order; names exclude the root; missing node; node count; node lookup |
| 4 | create | 6.2, 6.9 | unit | Folder record fields; file record fields; missing parent; file parent; duplicate identifier; duplicate sibling; invalid name; file record missing MIME; timestamp relation |
| 5 | rename | 6.3, 6.9 | unit | Successful patch; same-name no-op; sibling collision; root; missing node; invalid name; timestamp before creation |
| 6 | move | 6.4, 6.9 | unit | Successful two-operation batch and order; same-parent no-op; into self; into descendant; missing parent; file parent; root; collision in target; timestamp before creation |
| 7 | delete_subtree | 6.5, 6.9 | unit | Leaf; folder with nested children; post-order; siblings by name; root; missing node |
| 8 | list_children | 6.6, 5.6 | unit | Root children; nested children; name order; file parent; missing parent |
| 9 | search | 6.7, 5.6 | unit | Empty query; name substring case-insensitive; kind; status; MIME equality and absent MIME; root excluded; deterministic order |
| 10 | error_catalog | 7 | unit, fixtures | Every code maps to exactly one kind; every code appears once; no context text |
| 11 | move_properties | 6.4, 6.10 | property | Generated trees; every accepted move preserves the subtree and reachability; every rejected into-self or into-descendant move leaves the tree unchanged |
| 12 | delete_properties | 6.5, 6.10 | property | Generated trees; every accepted delete emits exactly the subtree; post-order holds; remaining nodes are exactly the complement; root survives |

Coverage target: at least 85 percent line coverage for the crate, with full coverage of tree validation, name rules, mutation error paths and ordering (technical-spec.md 14).

---

## 11. Fixtures

| Asset | Location | Purpose |
| --- | --- | --- |
| name_rules.txt | crates/unifs-vfs/tests/fixtures/ | One row per accepted or rejected name: expectation, then the exact text |
| error_kinds.txt | crates/unifs-vfs/tests/fixtures/ | Every section 7 code and its kind, in table order |

Fixtures are plain tab-separated text with no citations. Tests read them; production code does not.

---

## 12. Done criteria

- Every operation in section 4 is implemented and reachable from the library root.
- Tree build enforces every invariant in section 5.5 and name validation matches specs/unifs-types.md section 5.6.
- Create, rename, move and delete enforce sibling uniqueness, root protection, cycle prevention and subtree deletion.
- No-op rename and move return empty operation batches.
- Error codes and kinds match section 7 exactly, and the catalog is exhaustive.
- Every micro-feature in section 10 was written red first, now passes, and no test was weakened, skipped or deleted.
- Workspace checks pass: format, clippy with warnings denied, nextest for the crate, the dependency-rule script, and `cargo deny`.
- The crate contains no I/O, no clock, no randomness, no secrets, no comments, no spec citations, no `unsafe`, and no `unwrap`, `expect` or `panic` outside tests.
- The dependency manifest matches section 9.
- The spec stays consistent with blueprint.md, technical-spec.md and specs/unifs-types.md.

---

## 13. Decision log

| Topic | Decision | Basis |
| --- | --- | --- |
| Crate input | The current projection, as owned node records; the crate never reads the database | technical-spec.md 9.1, 9.2; blueprint.md 10.2 |
| Crate output | Ordered `VaultOp` batches plus typed results; the caller commits them | technical-spec.md 8.3, 9.2 |
| Identity and time | Caller-supplied; the crate generates none | technical-spec.md 4.1; default, not overruled |
| Name rule | Exactly the shared `unifs-types` node-name rule; separators, NUL and control characters rejected | specs/unifs-types.md 5.6; security review |
| Path representation | Identifier and name sequences; no slash-joined path parsing | blueprint.md 7.2; default, not overruled |
| Root | Unique, folder, immutable; excluded from search, not from child listing | specs/unifs-types.md 5.10; default, not overruled |
| Tree build input shape | Reject records that fail the shared shape rule instead of trusting the projection | technical-spec.md 4.3, 9.1; default, not overruled |
| Sibling uniqueness | Enforced on build, create, rename and move | blueprint.md 7.2; technical-spec.md 11.2 |
| Collision response | Return name.duplicate with kind Conflict; do not append a numeric suffix | technical-spec.md 11.2, 16 item 8; rebase owns suffixing |
| Identifier collision | Return node.exists with kind Conflict | technical-spec.md 4.3; default, not overruled |
| Same-name rename | Successful no-op with an empty batch | default, not overruled |
| Same-parent move | Successful no-op with an empty batch | default, not overruled |
| Move operations | `NodeMoved` then `NodeUpdated` carrying the modification time | specs/unifs-types.md 5.12; default, not overruled |
| Move cycle check | Walk the target's ancestors to the root | blueprint.md 7.2; default, not overruled |
| Delete output | `NodeDeleted` per subtree node only; parts and cloud objects are storage's job | technical-spec.md 10.6; blueprint.md 3.7 |
| Delete order | Iterative post-order, siblings by name, no recursion | technical-spec.md 4.1; default, not overruled |
| List order | Direct children by name then identifier | technical-spec.md 9.1; default, not overruled |
| Search semantics | AND across present criteria; case-insensitive name substring and MIME equality | technical-spec.md 9.1, 17 phase 5; default, not overruled |
| Search order | Name then identifier, root excluded | default, not overruled |
| Folder fields | Folder records carry the caller's encryption mode and key version because the shared record requires them | specs/unifs-types.md 5.6; default, not overruled |
| Timestamp relation | Modification time may be equal to or later than creation; it need not increase over the previous value | specs/unifs-types.md 5.6; default, not overruled |
| Error construction | One closed crate enum with a direct standard-library error implementation; no `thiserror` edge | technical-spec.md 4.3; AGENTS.md dependency instruction |
| Error content | Stable code and kind only; no names, identifiers, timestamps or free text | technical-spec.md 4.3, 4.4 |
| Builder error kinds | Integrity, because the projection comes from decoded vault data | technical-spec.md 4.3; default, not overruled |
| Caller misuse kinds | Bug for root protection, file parents and impossible moves; NotFound for absent targets; Conflict for collisions | technical-spec.md 4.3; default, not overruled |
| Thumbnails | Not created, changed or copied into summaries | specs/unifs-types.md 5.6; default, not overruled |
| Determinism | Every output order is fixed by section 5.6 and every request is a pure function of the tree | technical-spec.md 4.1; default, not overruled |
| Scope stop | UI and desktop composition remain out of scope for this delivery | AGENTS.md autonomous delivery policy |
