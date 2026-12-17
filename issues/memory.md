# Memory

Prefix `MEM`. Retention, leaks, unbounded growth and peak usage. `Arc`/`Rc` reference cycles were searched for and none were found in daemon/core code; the only deliberate leak is the wasm callback `mem::forget` (MEM-18).

---

### MEM-01 · HIGH · open · E2
**Whole `VaultState` deep-cloned per applied record / per commit**

- **Where:** `crates/app/src/commit.rs:88,131,201,313`, `crates/app/src/compaction.rs:15`, `crates/vault/src/state/apply.rs:10`, `crates/vault/src/state/mod.rs:184`
- **Evidence:** full entry and evidence in PERF-03. Peak is roughly 2× the vault per record application, and applying a backlog is N successive full clones; compaction clones on every commit even when the plan is empty.
- **Fix:** apply in place (validate first, rebuild on error) or copy-on-write state (`Arc<NodeRecord>`, persistent maps); plan compaction before cloning.

---

### MEM-02 · HIGH · open · E2
**Inline thumbnails live inside `VaultState` and are duplicated by every clone**

- **Where:** `crates/types/src/records/node.rs:51`, `crates/types/src/serde_byte_vec.rs:6`, `crates/vault/src/state/snapshot.rs:19-21`, `crates/vault/src/state/apply.rs:101,140-142,190-193`, `crates/db/src/apply/nodes.rs:37-44`
- **Evidence:** `inline_thumbnail: Option<Vec<u8>>` holds up to 8 KiB per node, is kept in `VaultState` and cloned with it, while the SQLite projection already stores only a `thumb_ref` pointing at the on-disk cache. 10k files ≈ 80 MiB, multiplied by every clone in MEM-01.
- **Fix:** keep only the reference in memory (the bytes already live in the cache dir), or at minimum `Arc<[u8]>` so clones share them.

---

### MEM-03 · HIGH · open · E2
**Compaction peak is 3–5 copies of the vault**

- **Where:** `crates/app/src/compaction.rs:15,51,54,68`, `crates/vault/src/state/snapshot.rs:81-93`, `crates/vault/src/cbor.rs:11-15`, `crates/vault/src/stored.rs:65-75,97-99`, `crates/support/src/config/mod.rs:85-86`
- **Evidence:** state clone → `to_snapshot_payload` clones every node/part/account → `encode_snapshot` builds a full ciborium `Value` tree → compressed → encrypted copies → the just-uploaded snapshot is re-downloaded and fully decoded again to verify. With the default 128 MiB decode cap and 256 MiB object cap, peak can exceed 1 GiB for a large vault.
- **Fix:** plan without cloning, encode from `&VaultState`, stream compress+encrypt, verify with the provider checksum instead of re-download+decode, and drop each stage before the next.

---

### MEM-04 · HIGH · open · E2
**Rebuild retains every change record since the snapshot, plus a snapshot clone**

- **Where:** `crates/app/src/vault_rebuild.rs:151,178,187`, `crates/vault/src/state/mod.rs:184,204`, `crates/db/rebuild.rs:63,72,90,108,181`
- **Evidence:** decoded `ChangeRecordHeader`s (owning operations, inline thumbnails and part lists) are accumulated in a `Vec` as large as the whole history since the last snapshot; `replay` clones the snapshot again; the DB rebuild then clones every node into `by_parent`, every thumbnail into `assets`, every part into per-file vectors and the whole thumbnail map again.
- **Fix:** decode → apply → drop one record at a time, consume the snapshot in `replay`, insert nodes parent-first from an id→ref index, and write thumbnails straight to the cache file.

---

### MEM-05 · HIGH · open · E2
**The `vault_apply` journal is an append-only log of every applied operation, and recovery reads it whole**

- **Where:** `crates/db/src/apply/mod.rs:52-65`, `crates/db/src/database/meta_store.rs:186-197`, `crates/app/src/recovery/mod.rs:38`, `crates/app/src/storage_adapters/db_ports.rs:122`, `crates/db/src/database/journal.rs:150-170`, `crates/db/rebuild.rs:146,188-205`
- **Evidence:** every operation inserts a row (payload = encoded `JournaledOp` including the full `VaultOp` and thumbnails); applying only flips state. Nothing ever deletes applied `vault_apply` rows (rebuild deletes them and re-inserts every op since the snapshot as `Applied`). Every recovery read materializes the whole set into `Vec<JournalEntry>`. A 100k-op vault with thumbnails is easily hundreds of MiB in SQLite and in RAM during recovery.
- **Fix:** delete `vault_apply` rows once their projection transaction commits (the journal is for crash recovery, not history), prune after compaction, page/filter recovery reads, and keep `auto_vacuum` on.

---

### MEM-06 · MEDIUM · open · E2
**Every request event is buffered before anything is sent**

- **Where:** `crates/ipc/src/connection/client.rs:270-301`
- **Evidence:** full entry in IPC-06. A long transfer retains ~36k events per request in a `Vec` and defeats streaming progress.
- **Fix:** forward events as they arrive, or flush on backpressure.

---

### MEM-07 · MEDIUM · open · E2
**WebSocket message limits left at library defaults**

- **Where:** `crates/ipc/src/server.rs:89`, `crates/ipc/src/tcp_server.rs:68`, `crates/ipc/src/client.rs:54,69`
- **Evidence:** full entry in SEC-04. Up to 64 MiB buffered per message × 64 connections before the 1 MiB app check runs.
- **Fix:** cap at 1 MiB via `WebSocketConfig`.

---

### MEM-08 · MEDIUM · open · E2
**`AppliedLog.winners` is unbounded on pull-only clients, and cloned every poll**

- **Where:** `crates/sync/src/polling.rs:11-14`, `crates/app/src/compaction.rs:107`, `crates/app/src/sync_flow.rs:47`
- **Evidence:** one `ChangeRecordName` per applied revision is kept, but pruning only happens in compaction, which only runs after a **local** commit. A device that only pulls never compacts, so the map grows forever, and it is deep-cloned on every poll.
- **Fix:** prune against the snapshot revision after each successful poll/rebuild, and pass `&PollState` instead of cloning.

---

### MEM-09 · MEDIUM · open · E2
**Rebase copies every node name per invocation and all sibling names per op**

- **Where:** `crates/sync/src/rebase/tree.rs:27-43,81-91`, called from `crates/app/src/commit.rs:132,314`, `crates/sync/src/rebase/apply.rs:48,77,114`
- **Evidence:** a full `BTreeMap<NodeId, PlannedNode>` with `name.clone()` is built from the whole vault per applied winner, and `names_in` allocates a `BTreeSet<String>` of all siblings for every create/rename/move: O(n²) allocations when creating many files in a large folder.
- **Fix:** borrow from `VaultState` with an overlay for planned changes; maintain a per-parent name index.
- **Cross-ref:** PERF-06.

---

### MEM-10 · MEDIUM · open · E2
**UI keeps passwords and recovery keys in non-zeroizing buffers**

- **Where:** `crates/ui-nsh/src/components/settings/context.rs:18-22`, `actions.rs:94,147`, `recovery.rs:126,158`
- **Evidence:** full entry in SEC-05.
- **Fix:** `Zeroizing<String>`/`SecretString` in signals, cleared on dialog close.

---

### MEM-11 · MEDIUM · open · E2
**Operation registry mutex held across SQLite I/O**

- **Where:** `crates/app/src/ops.rs:156-202`
- **Evidence:** full entry in IPC-15; progress/list queries block behind an fsync'd insert.
- **Fix:** persist outside the lock.

---

### MEM-12 · MEDIUM · open · E2 (dev-only)
**`provider-local` retains whole files and re-copies them in RAM**

- **Where:** `crates/provider-local/src/state.rs:59,68,83,84,90`, `crates/provider-local/src/provider.rs:306`, `crates/provider-local/src/session.rs:117,137,190-197`
- **Evidence:** `StoredObject.bytes` and `Account.objects` keep every object's contents for the process lifetime; upload-session buffers hold whole files and clone the entire buffer per piece (O(n²) copying); MD5 is computed over a clone and another clone is stored; `issued_page_tokens` grows forever.
- **Fix:** keep object bytes only in the on-disk `ObjectStore`, append pieces to the staging file instead of buffering, cap/clear page tokens.
- **Cross-ref:** PERF-13.

---

### MEM-13 · LOW · open · E2
**Full node tree rebuilt per file/mutation command**

- **Where:** `crates/app/src/files/mod.rs:37-40`, `crates/vfs/src/tree.rs:11,131-145`, `crates/app/src/files/upload.rs:112`, `crates/app/src/files/mutations.rs:30,54,73,89`
- **Evidence:** every upload or mutation loads all nodes and builds two `BTreeMap`s (vfs also clones every name into `child_names`).
- **Fix:** answer the specific checks with indexed queries (parent kind, node exists, sibling name) or maintain the tree incrementally.
- **Cross-ref:** PERF-08.

---

### MEM-14 · LOW · open · E2
**Query paths materialize everything and then run N+1**

- **Where:** `crates/app/src/queries/mod.rs:111-119,160-171`
- **Evidence:** all children of a folder are loaded and then `part_count` runs per file; `resolve_path` loads all children per path segment.
- **Fix:** SQL join/count, lazy row iteration, `(parent_id, name)` index.
- **Cross-ref:** PERF-04.

---

### MEM-15 · LOW · open · E2
**`QueryContext` duplicates state and re-clones `flag_reasons` after every command; deleted nodes' flag reasons are never purged**

- **Where:** `crates/app/src/dispatch.rs:220-223`, `crates/app/src/queries/source.rs:47-50`, `crates/app/src/state/mod.rs:112`, `crates/app/src/files/download.rs:119-123`
- **Fix:** share the map behind `Arc` and send deltas; remove entries on node deletion.

---

### MEM-16 · LOW · open · E2
**Query tasks queued unbounded through dropped `spawn_blocking` handles**

- **Where:** `crates/app/src/dispatch.rs:121-123`
- **Evidence:** under load the blocking-pool queue is unbounded and each closure retains `Arc<Mutex<CoreState>>`, the query context and the envelope.
- **Fix:** bound with a semaphore or use a dedicated query thread.

---

### MEM-17 · LOW · open · E2
**Argon2 is the dominant single allocation**

- **Where:** `crates/support/src/config/mod.rs:73`
- **Evidence:** the default `argon2_memory_kib` is 65 536 (64 MiB per derivation). Derivations are sequential today, but any concurrency (multiple unlock/rotate flows) multiplies it.
- **Fix:** keep derivations serialized and validate the configured limits.

---

### MEM-18 · LOW · open · E2
**Transfer-path copies and churn (grouped)**

- `crates/storage/src/upload/feed.rs:39-55` allocates `vec![0u8; read_size]` (8 MiB by default) on every `read_more`; keep a scratch buffer field.
- `crates/storage/src/transform/objects.rs:15-24,66-78` and `crates/storage/src/transform/container_transform.rs:55-68,120-128` copy every piece (`to_vec`) for plain mode even though the caller could take ownership or use `Bytes`.
- `crates/provider-gdrive/src/upload.rs:239` copies each piece again with `.body(piece.to_vec())`; `crates/provider-gdrive/src/download.rs:43` allocates per chunk.
- `crates/crypto/src/container/streaming.rs:124,149` clones the header on every `push`/`finish`; `:137-139` drains from the front of the buffer (memmove per push).
- `crates/storage/src/download/mod.rs:150-164` `download()` buffers the whole file in memory (`VecSink`); prefer `download_to` everywhere.
- `crates/storage/src/download/window.rs:32-33,42-59` fetches and decodes the whole stored window before writing (2× range size resident).
- `crates/ipc/src/browser_client.rs:45-71` `mem::forget`s the WebSocket `Closure`s on every connect; reconnect loops grow memory monotonically.
- Combined, the transfer path makes ~2-3 full-file copies per transfer; fixing them reduces memory bandwidth and peak memory.
