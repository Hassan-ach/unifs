# Delete

Delete removes one item and everything below it from the vault tree, deletes the stored provider objects, and records the change as vault revisions. There is no recycle bin and the app cannot undo it.

## Trigger

On the Drive page, each entry's row menu offers **Delete** (`FileRowAction::Delete` in `crates/ui-nsh/src/components/file_browser/entry_list.rs`). There is no separate selection-based Delete button.

Choosing it opens a confirmation dialog titled `Delete “<name>”?` with the description `This removes the item from the vault.` (`dialogs::delete_dialog` in `crates/ui-nsh/src/components/file_browser/dialogs.rs`). Confirm is the danger-styled **Delete** button; it submits `Command::Delete { node_id }` with a new `RequestId`.

The command carries only the node id, so the affected set is whatever sits under that node in the current tree. Deleting a folder deletes its whole subtree.

Delete is a mutation. The operation registry records its request id, so a repeated id returns the cached terminal event. The core broadcasts `GlobalEvent::SyncStateChanged` before and after the command.

Any core client can submit the same command.

```mermaid
flowchart TD
    A["Drive row menu: Delete"] --> B["Confirmation dialog with the item name"]
    B -->|"Cancel"| C["Nothing submitted"]
    B -->|"Confirm Delete"| D["Command::Delete with node_id"]
    D --> E["New RequestId; mutation recorded"]
    E --> F["SyncStateChanged before and after"]
    F --> G["Subtree under node_id in the current tree"]
```

## Steps

1. **client → protocol.** The client submits `Command::Delete { node_id }` with a new `RequestId` and listens on the request stream. The core answers `RequestEvent::Accepted`.

2. **protocol → app.** `dispatch::run_command` marks the operation running and calls `commands::execute`, which routes `Delete` to `files::delete`. The function first requires an unlocked session (`app.vault.locked`).

3. **app → vfs.** The app builds a `Tree` from the projection rows and calls `delete_subtree(node_id)`. The result lists the affected nodes in post-order, children before parents, and includes the node itself. A missing node and the root are rejected here.

4. **app → db.** For every affected row that is a file and is not already `Deleting`, the flow builds `NodeUpdated { status: Deleting }`. Folders are not marked. All patches go into one local operation list.

5. **app → vault → provider-api → db.** When the list is not empty, `commit_ops` seals it into one change record at the next vault revision, uploads it to the Master account's vault location, resolves the revision race and applies it. The projection then holds the files as `Deleting`, and queries hide `Deleting` rows.

6. **app → storage.** For each affected file that has part rows, the flow calls `delete_objects` with a `DeleteRequest`: the file id, one `DeletePartLocation` per part, and the configured retry policy. The operation id is `operation_id(request_id, node_id, 3)`, which XORs the request-id bytes with the node-id bytes and a tag, so every file in one command gets its own journal id.

7. **storage → provider-api (provider-gdrive).** `DeleteJournal` starts at `Planned`, moves to `MarkedDeleting`, then deletes every part object on the account that holds it. A `provider.delete.not_found` answer counts as success, so repeating a delete is safe. Other errors are retried by kind (`Transient`, `RateLimited`, and a quota error with a known delay) and then returned.

8. **storage → db.** The journal row is saved before the first provider call and after the parts are gone. The `DeleteRemoved` change the journal emits is captured only; storage does not write the vault.

9. **app → vault → provider-api → db.** After every file in the subtree has been processed, one change record carries `NodeDeleted` for all affected nodes in post-order. The vault state rejects deleting a folder that still has children, which is why the order matters. The projection deletes each node row; its part rows are removed by the foreign-key cascade.

10. **app → db.** `finish_delete` moves each successful journal from `NodeRemoved` to `Done`. The database adapter marks the row applied only at `Done`.

11. **app → protocol → ui-nsh.** `CommandResult::Deleted { node_id }` closes the confirmation and the window reloads the current folder or search.

Both commits end with `after_commit`. It mirrors vault objects to the Backup account, where a failure only sets an internal flag, and then runs compaction, where a failure is logged. Compaction can write a snapshot and remove the change record, which forces a device that has not yet applied that revision to rebuild.

A file with no parts, for example a node whose upload never finished, is skipped in steps 6 to 8 and removed by step 9 alone.

The flow creates its own `CancelFlag` for storage retries and never cancels it. The Operations page offers Cancel for any running operation, but delete does not watch the command flag; only upload and download pass it into their transfer loops.

```mermaid
flowchart TD
    A["Delete node_id"] --> B["delete_subtree: post-order affected list"]
    B --> C["Commit 1: NodeUpdated Deleting for files"]
    C --> D["delete_objects per file: Planned, MarkedDeleting, PartsDeleted"]
    D --> E["Commit 2: NodeDeleted for all nodes in post-order"]
    E --> F["finish_delete: NodeRemoved to Done"]
    F --> G["Deleted"]
```

### Delete journal

| State | Set after | Projection at that moment |
| --- | --- | --- |
| `Planned` | The journal row is written, before the first provider call. | The file is `Deleting`. |
| `MarkedDeleting` | The `Marked` event was applied; each part is about to be deleted. | The file is `Deleting`. |
| `PartsDeleted` | Every part object is gone. | The file is `Deleting`. |
| `NodeRemoved` | The captured `DeleteRemoved` change; no projection write. | The file is `Deleting`. |
| `Done` | The removal commit has landed and `finish_delete` ran. | The node is gone. |

Every pending state, including `Planned`, rolls forward at recovery. `Done` is skipped because it is saved as applied.

## Sequence diagram

The diagram shows one delete command and its three stopping points: the `Deleting` commit, a provider delete, and the removal commit.

```mermaid
sequenceDiagram
    participant UI as ui-cli
    participant Core as app
    participant Vfs as vfs
    participant Vault as vault
    participant DB as db
    participant Storage as storage
    participant Drive as provider-gdrive

    UI->>Core: Command::Delete { node_id }
    Core->>Vfs: delete_subtree (post-order list)
    Core->>Vault: seal change record with NodeUpdated { Deleting }
    Core->>Drive: upload change record
    Drive-->>Core: stored object
    Core->>Vault: resolve revision race
    Core->>DB: apply record
    alt commit or provider upload fails
        Core-->>UI: Failed(commit or provider code)
    else marked
        Core->>Storage: delete_objects(parts, journal)
        Storage->>Drive: delete_object per part
        alt provider error
            Storage-->>Core: provider.transient
            Core-->>UI: Failed, file stays Deleting
        else parts gone
            Core->>Vault: seal change record with NodeDeleted
            Core->>Drive: upload removal change record
            Core->>DB: apply record in one transaction
            alt removal commit fails
                Core-->>UI: Failed, journals stay pending
            else applied
                Core->>Storage: finish_delete (NodeRemoved to Done)
                Core-->>UI: Deleted
            end
        end
    end
```

## Failure paths

| Failure | What is kept or rolled back | What the user sees |
| --- | --- | --- |
| Vault locked (`app.vault.locked`) | Nothing changed. | The window does not offer Delete while locked; a direct client gets "Unlock the vault to continue." |
| Node missing or it is the root (`vfs.node.not_found`, `vfs.node.root_protected`) | Nothing changed. | The vault-tree message; nothing is deleted. |
| `Deleting` commit fails (`app.sync.paused`, `app.sync.rebase_conflict`, `app.sync.stale_key`, or a vault, provider or database code) | No marker is written and no provider object is touched. The file stays `Complete`. | The error notice; the row is still listed. A rebase conflict means another device changed the same nodes, and the pending operations are discarded. |
| A foreign change touches any node in the subtree | The winner is applied first, then the local operations are rebased. Any local operation on a node the winner touched conflicts (`SameNode`), including a node the winner deleted; `NodeMissing` applies only when the node is absent from both the winner touch set and the local tree. | `app.sync.rebase_conflict`; the row is still listed. Repeat the delete on the current state. |
| Provider delete fails (`provider.transient`, `provider.rate_limited`, `provider.auth.expired`, `provider.daily_limit`) | Earlier files in the same command keep their journals at `NodeRemoved` or `MarkedDeleting`; later files are not attempted. All files in the subtree stay `Deleting` and the removal commit never runs. | The provider message in the Drive notice. After a reload the rows are gone from the listing, because queries hide `Deleting` nodes. |
| A part's account has no provider, for example a disconnected account (`storage.provider.missing`) | Same as a provider failure. | The storage message. |
| Removal commit fails after the provider objects are gone | The objects stay deleted; the nodes stay `Deleting`; the journals stay at `NodeRemoved`. | The error notice. A repeat of the delete finds the nodes still in the tree and deletes again. The pending journals are finished by `UnifsApp::recover_interrupted`, which runs at daemon startup. |
| `finish_delete` fails (`db.*`, `storage.journal.store`) | The removal record is already applied, so the node is gone from the projection, and the journal stays pending at `NodeRemoved`. | The database or storage message. A repeat with the same node id fails with `vfs.node.not_found`; the journal stays pending unless `UnifsApp::recover_interrupted` is run. |
| Backup mirror or compaction fails after a commit | The commit stands. Compaction failure is logged; mirror failure only sets `backup_behind`. | Nothing; the command succeeds. |
| Cancel while running | The command-level flag is checked before execution only, and the delete retry loop uses its own flag. | A `CancelOperation` sent before the command starts fails it with `app.operation.cancelled` and nothing changes. One sent while it runs does not stop the delete, but the registry rewrites the terminal event to `app.operation.cancelled` because the operation is marked cancelled. |

The Drive notice shows the last error and stays until the next action.

```mermaid
flowchart TD
    A["Delete failure"] --> B{"Stage"}
    B -->|"locked, missing node or root"| C["Nothing changed"]
    B -->|"Deleting commit"| D["No marker, no object touched; file stays Complete"]
    B -->|"provider delete"| E["Files stay Deleting; removal commit never runs"]
    B -->|"removal commit after objects are gone"| F["Nodes stay Deleting; journals at NodeRemoved"]
    B -->|"finish_delete"| G["Node gone; journal pending at NodeRemoved"]
    B -->|"backup mirror or compaction"| H["Commit stands; command succeeds"]
    B -->|"cancel"| I["Checked before execution only; a running delete continues"]
```

## Links

Concepts: [Unified virtual drive](../concepts/unified-drive.md), [Master Vault](../concepts/master-vault.md), [Local projection](../concepts/local-projection.md), [Operation journals](../concepts/operation-journals.md), [Sync protocol](../concepts/sync-protocol.md), [Error model](../concepts/error-model.md), [UI and core message bus](../concepts/ui-bus.md).

Crates: [ui-nsh](../crates/ui-nsh.md), [protocol](../crates/protocol.md), [app](../crates/app.md), [vfs](../crates/vfs.md), [storage](../crates/storage.md), [vault](../crates/vault.md), [db](../crates/db.md), [provider-api](../crates/provider-api.md), [provider-gdrive](../crates/provider-gdrive.md).

Related flow: [Sync poll and conflict](sync-poll-and-conflict.md) describes the commit path and the revision race in full.

Rustdoc: [`Tree`](../api/vfs/tree/struct.Tree.html), [`DeletedSubtree`](../api/vfs/struct.DeletedSubtree.html), [`delete_objects`](../api/storage/delete/fn.delete_objects.html), [`DeleteJournal`](../api/storage/journal/delete/struct.DeleteJournal.html), [`DeleteState`](../api/storage/journal/delete/enum.DeleteState.html), [`DeleteEvent`](../api/storage/journal/delete/enum.DeleteEvent.html), [`finish_delete`](../api/storage/delete/fn.finish_delete.html), [`resume_delete`](../api/storage/delete/fn.resume_delete.html), [`DeleteRequest`](../api/storage/delete/struct.DeleteRequest.html), [`VaultState`](../api/vault/state/struct.VaultState.html), [`Command`](../api/protocol/enum.Command.html), [`CommandResult`](../api/protocol/enum.CommandResult.html), [`AppError`](../api/app/enum.AppError.html), [`RecoveryReport`](../api/app/struct.RecoveryReport.html).

Tests: `crates/vfs/tests/delete.rs` pins the post-order list and the root and missing-node errors. `crates/storage/tests/journal.rs` and `crates/storage/tests/pipeline.rs` cover the delete state machine. `crates/app/tests/core_bus/file_transfers.rs` covers a full upload, download and delete. `crates/app/tests/core_bus/restart_recovery.rs` fails a provider delete and resumes it after a restart. The confirmation dialog is `delete_dialog` in `crates/ui-nsh/src/components/file_browser/dialogs.rs`.
