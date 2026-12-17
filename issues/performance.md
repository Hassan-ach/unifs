# Performance

Prefix `PERF`. No benchmarks exist in the repository, so every severity here is reasoned from code and data-structure analysis, not measured.

---

### PERF-01 · HIGH · open · E2
**Every mutation re-lists the entire remote vault several times**

- **Where:** `crates/app/src/objects.rs:48-128`; callers `crates/app/src/commit.rs:109,231,285,297`, `crates/app/src/compaction.rs:21,31`, `crates/app/src/backup.rs:45-46`, `crates/app/src/sync_flow.rs:43-44`, `crates/app/src/vault_rebuild.rs:145`
- **Evidence:** one mutating command runs, in order: `change_records()` (full list), upload, `envelopes()` (full list), `latest_snapshot_key_version()` → `snapshots()` (full list plus a header download of the newest snapshot), `change_records()` again, then `after_commit()` → `maybe_compact()` lists snapshots and change records again even when the plan is empty, and if a backup account exists `backup::mirror()` lists master vault, backup vault, master recovery and backup recovery. That is ~6 full listings per mutation without a backup and ~10+ with one; a single-file upload does two commits (pending + final) plus two `after_commit` calls, so ~12 listings per uploaded file. On GDrive each listing page also performs an extra folder-verification GET (`crates/provider-gdrive/src/provider/mod.rs:325` → `http.rs:54-77`). Every caller also re-parses the listing into candidates (`objects.rs:75-128`).
- **Verify:** integration test that counts provider list requests for one file upload (testkit records calls); assert the count after the fix.
- **Fix:** fetch the vault-object listing once per command and pass it down (records, snapshots and envelopes are derivable from it); gate `maybe_compact` on cheap counters before listing; reuse the session's known snapshot key version; cache parsed candidates keyed by object name (objects are immutable).
- **Confirmed by:** two independent reviewers (performance, daemon/desktop quality).

---

### PERF-02 · HIGH · open · E2
**Per-piece journal persistence: full-journal serialization plus a SQLite commit (fsync) for every uploaded piece**

- **Where:** `crates/storage/src/upload/pieces.rs:120-127` (retry path `:152-159`), `crates/app/src/journal_codec/storage/codec.rs:10-90`, `crates/app/src/storage_adapters/db_ports.rs:49-96`, `crates/db/src/database/lifecycle.rs:37-41`, `crates/storage/src/upload/mod.rs:106-108`
- **Evidence:** after every sent piece (`transport_piece_size` default 8 MiB) the upload applies `PieceSent` and saves the journal. Saving CBOR-encodes the entire `UploadJournal` (all parts, tokens, hashes) and runs a `SELECT` + `UPDATE` on SQLite in autocommit; `synchronous` stays at SQLite's default FULL, so every commit fsyncs the WAL. A 100 GiB upload is ~12.8k encodes + fsyncs, and the journal is also deep-cloned per save. Serialization cost grows with the part list (O(parts²) over the transfer).
- **Fix:** checkpoint every N pieces or every few hundred ms (crash resume only needs coarse granularity), keep `confirmed_offset` in memory between checkpoints, set `PRAGMA synchronous=NORMAL` for WAL (safe against app crashes; loses only the last commits on power loss, which the journal tolerates), and encode only the changed part entry.
- **Confirmed by:** two independent reviewers (performance, memory).

---

### PERF-03 · HIGH · open · E2
**`VaultState` is deep-cloned for every applied change record and every commit**

- **Where:** `crates/app/src/commit.rs:88,131,201,313`, `crates/app/src/compaction.rs:15`, `crates/vault/src/state/mod.rs:59` (derived `Clone`), `:184` (`from_snapshot(snapshot.clone())`), `crates/vault/src/state/apply.rs:10`
- **Evidence:** `apply_change_record` consumes `self`, so callers clone the whole state first. `VaultState` owns `BTreeMap<NodeId, NodeRecord>`, `BTreeMap<NodeId, Vec<PartRecord>>` and account maps; each clone copies every record including `String` names and part vectors. Applying R records during catch-up costs O(R × N) record copies; a single mutation at N = 100k nodes copies 100k+ records. `replay` additionally clones the entire decoded snapshot up front.
- **Fix:** apply records in place (`&mut self`) with validation before mutation, or use persistent maps (`im`, `rpds`) so an apply is O(touched); change `from_snapshot` to take a reference.
- **Cross-ref:** MEM-01.
- **Confirmed by:** two independent reviewers (performance, memory).

---

### PERF-04 · MEDIUM · open · E2
**Query N+1: part counts load every part row per file, and search re-queries per hit**

- **Where:** `crates/app/src/queries/mod.rs:39-45` (`part_count` → `db.parts()`), used by `list_folder` at `:118` and `search` at `:193`; per-hit node lookup at `:188`
- **Evidence:** `list_folder` runs one SQL query per file entry just to count parts, decoding every `PartRecord` (provider hash, ids, timestamps) to produce a `u32`; a folder with 1000 files means 1000 queries and thousands of decoded rows. `search` does two queries per hit (node + parts), up to 100 by default.
- **Fix:** `SELECT file_id, COUNT(*) FROM parts WHERE file_id IN (…) GROUP BY file_id` (or a join in `children_of`) and pass counts down; fetch search nodes in one `IN` query.
- **Cross-ref:** MEM-14.

---

### PERF-05 · MEDIUM · open · E2
**Search join cannot use the `nodes` primary key**

- **Where:** `crates/db/src/search.rs:41-48`
- **Evidence:** `JOIN nodes n ON lower(hex(n.node_id)) = node_names.node_id` applies functions to the indexed column, so SQLite cannot use the rowid/PK index; it scans `nodes` per FTS hit or builds an automatic index over the expression. `node_names` also stores the id as hex TEXT, forcing the conversion. Cost grows with vault size × hits.
- **Fix:** store the raw `node_id` BLOB in the FTS5 table's UNINDEXED column (FTS5 columns are typeless) and join `n.node_id = node_names.node_id`, or use `unhex()` on SQLite ≥ 3.41.

---

### PERF-06 · MEDIUM · open · E2
**Rebase tree operations are O(N) per local operation**

- **Where:** `crates/sync/src/rebase/tree.rs:81-91` (`names_in` scans all nodes and allocates a `BTreeSet<String>`), `:93-95` (`child_count` scans all nodes); called per op from `crates/sync/src/rebase/apply.rs:48,77,114,143`
- **Evidence:** `names_in(parent, …)` filters the whole node map instead of looking at children of `parent`, so rebasing M pending operations over N nodes is O(M × N) with a set allocation each time; `child_count` is likewise a full scan.
- **Fix:** maintain a `BTreeMap<Option<NodeId>, BTreeSet<String>>` children-by-parent index and a child counter inside `Tree`, updated on insert/remove/move/rename.
- **Cross-ref:** MEM-09.
- **Confirmed by:** two independent reviewers (performance, memory).

---

### PERF-07 · MEDIUM · open · E2
**Winner selection is O(revisions × candidates) and repeated in every sync path**

- **Where:** `crates/sync/src/polling.rs:183-193`, `crates/sync/src/revision.rs:36-45`, `crates/app/src/vault_rebuild.rs:156`, `crates/app/src/sync_flow.rs:71`, `crates/app/src/compaction.rs:32-40`
- **Evidence:** `grouped_winners` builds a revision set and then calls `select_revision_winner` per revision, each scanning the full candidate slice. Quadratic in record count, run on every 60 s poll and per rebuild/compaction. Compaction bounds steady-state history at ~100 records, but a device catching up from an old snapshot, or a vault where compaction has not run, pays O(R²) plus a clone per winner.
- **Fix:** one pass grouping candidates by revision (`BTreeMap<u64, Vec<&RevisionCandidate>>`) and selecting each group's minimum by the comparator, O(R log R); reuse the grouping across `plan_poll`, apply and compaction.
- **Confirmed by:** two independent reviewers (performance, memory).

---

### PERF-08 · MEDIUM · open · E2
**Per-file upload setup repeats vault-wide work and remote quota calls**

- **Where:** `crates/app/src/files/upload.rs:112` (`tree(state)` per file), `:154` (`account_spaces`), `crates/app/src/storage_adapters/mod.rs:74-87` (`provider.account_info()` per account per file), `crates/storage/src/upload/orchestration.rs:64-69`, `crates/storage/src/upload/pieces.rs:29-49` (`ensure_location` per part)
- **Evidence:** for every file in a multi-file upload the daemon loads all nodes from SQLite and rebuilds the whole tree, makes a remote `account_info()` HTTP call per account to recompute quota/placement, and calls `ensure_location(Data)` once per part directly on the provider, bypassing `CoreState`'s cached `LocationIds` (`crates/app/src/state/session.rs:178-201`). On GDrive `ensure_location` costs two list requests, so a 3-part file adds ~6 requests on top of quota calls.
- **Fix:** hoist `tree()`, `providers()` and `account_spaces()` out of the per-file loop (recompute placements in memory), cache the `Data` location once per upload, and refresh quota once per batch.
- **Cross-ref:** MEM-13.
- **Confirmed by:** two independent reviewers (performance, memory).

---

### PERF-09 · MEDIUM · open · E2
**Backup mirroring and compaction planning run after every commit**

- **Where:** `crates/app/src/commit.rs:161-166`, `crates/app/src/backup.rs:67-101`, `crates/app/src/compaction.rs:12-46`; call sites `crates/app/src/files/upload.rs:130,284`, `crates/app/src/files/mutations.rs:42,62,78,107`
- **Evidence:** every mutation triggers a full backup mirror (four remote listings plus per-object `find_by_name` when a backup account exists) and a compaction plan (two remote listings plus a full `VaultState` clone at `compaction.rs:15`) even when nothing will be copied or compacted. Uploads call it twice per file.
- **Fix:** debounce: run mirroring/compaction on a background task every N seconds or after K commits (they are maintenance, not correctness), and gate `maybe_compact` on cheap counters before listing; derive the snapshot payload without cloning the whole state.
- **Confirmed by:** two independent reviewers (performance, daemon/desktop quality).

---

### PERF-10 · LOW · open · E2
**Serial part checks and serial record downloads**

- **Where:** `crates/storage/src/download/mod.rs:201-209`, `crates/app/src/vault_rebuild.rs:77-95,155-186`
- **Evidence:** download stats every part sequentially before streaming (N extra round trips of latency); rebuild downloads change records and snapshots one at a time.
- **Fix:** batch stats; fetch with bounded concurrency (`buffer_unordered`).

---

### PERF-11 · LOW · open · E2
**`verify_folder` HTTP request on every list page**

- **Where:** `crates/provider-gdrive/src/provider/mod.rs:325` → `crates/provider-gdrive/src/provider/http.rs:54-77`
- **Evidence:** every listing page first GETs the folder metadata; a multi-page listing pays one extra request per page.
- **Fix:** validate once per listing operation or rely on error mapping from the list call itself.

---

### PERF-12 · LOW · open · E3
**UI builds signals/effects inside render, and the operations page re-queries up to 10×/s**

- **Where:** `crates/ui-nsh/src/components/file_browser/mod.rs:25-27`, `crates/ui-nsh/src/components/operations.rs:23-54`, `crates/app/src/ops.rs:227-260`
- **Evidence:** `BrowserSignals::new()` + `mount_effects()` and the operations `effect(...)` are created inside what look like per-render component functions; if the framework re-invokes them (tab switches, epoch bumps), state resets and effects re-subscribe, causing duplicate queries/loads. The operations page re-queries `ListOperationsDetailed` on every `operations_epoch` bump (up to 10×/s during progress) and the query sorts all entries each time.
- **Note:** nsh_core re-render semantics are external to this repo; confirm before changing.
- **Fix:** hoist signals/effects to mount scope; throttle the operations query.

---

### PERF-13 · LOW · open · E2
**`provider-local` object store is a linear-scan `Vec`**

- **Where:** `crates/provider-local/src/state.rs:170-190` (`object_info`, `is_folder`, `session`), `:117-119` (`object_sum` per quota query)
- **Evidence:** every object/session lookup scans all objects, and `account_info` sums all object sizes on each call (called per upload file): O(N) per lookup, O(N²) across a run. Dev-only, but it slows the whole test suite.
- **Fix:** `HashMap` indexes by name/id and a maintained size counter.
- **Cross-ref:** MEM-12.

---

### PERF-14 · LOW · open · E2
**Miscellaneous allocation and startup churn**

- `crates/db/src/records/nodes.rs:209,215,223,230` build SQL with `format!` on every call; use consts.
- `crates/db/src/database/journal.rs:117-148` and `crates/db/src/apply/mod.rs:99,215-217` re-read and re-write `meta.local_revision` per operation instead of once per record.
- `crates/ui-nsh/src/state/events.rs:37-42` uses `list.push` + `list.remove(0)` on a ≤50-element list.
- `crates/oauth-kit/src/default_port.rs:57-65` uses `block_in_place` + `block_on` from async contexts for the OAuth callback wait, and `:207-209` rescans the whole request buffer (`windows(4)`) per read.
- No `[profile.release]` tuning in `Cargo.toml`; `lto = "thin"` and `codegen-units = 1` are a free runtime win.
