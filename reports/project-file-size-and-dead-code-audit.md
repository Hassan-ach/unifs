# Project-wide file-size, split & dead-code audit

Generated: 2026-11-30
Scope: every `.rs`, `.toml` and `.sql` file in the workspace (532 files, 90,382 lines).
Method: full line-count inventory, then parallel read-only analysis of every file over 400 lines.
No files were modified by this audit.

**Final status:** Both phases are **complete**. Phase 1: 25 planned source splits + 2 approved extras (`e2f45e6` … `6d2093e`). Phase 2: 11 commits extracting every inline test module from `src/` and splitting the large test files (`b9ded3a` … `c7387b5`). All 38 work units were gated individually; final gate green — fmt, clippy `-D warnings`, **1877/1877 tests**, `cargo deny check`, dependency rules, plus the feature-enabled desktop build. No behavior, format, API, or contract change; no functions were deleted; CI test selectors changed where test files were split.

**Known limitation:** a handful of `#[cfg(test)]` helper *items* (not modules) remain in implementation files (e.g. a test-only constructor in `app/src/ops.rs` and test-only imports/re-exports). All test *modules* are out of `src/`.

**Path note:** All `file:line` locations in sections 1–6 describe the tree as it was **before** the refactor splits were applied (pre-split state). Section 7.1 lists the current post-split paths for every split file. Do not use pre-split paths to navigate the current tree.

---

## 1. Criteria and vocabulary

### Size rule (`AGENTS.md`)

- **200–400 lines** — typical target.
- **800 lines** — hard maximum.
- Anything above 400 is a split candidate; anything above 800 is overdue.

### What a "seam" is

A **seam** is a natural cut line inside a file — a place where the code already separates cleanly and can be moved into its own file with minimal friction. Seams found in this project are:

| Seam type | Example |
|---|---|
| Distinct `impl` block | `impl CoreState` in `app/src/state.rs:277`; `impl Mutation` vs `impl Workspace` in `ui-gpui/src/shell/mutations.rs:20,75` |
| Struct/enum cluster | four independent state machines in `storage/src/journal.rs` (upload 27, download 337, delete 487, relocation 629) |
| Format boundary | `app/src/journal_codec.rs:443` — storage-journal codec ends, independent key-journal codec begins |
| Encode/decode half | `provider-local/src/persist.rs` encode 23–198, decode 200–485 |
| Test boundary | `#[cfg(test)] mod tests` at `app/src/state.rs:786` |

A **good seam** means the split is a verbatim move (low risk). A **bad seam** means you must untangle shared private helpers or split one long function (higher risk). `journal_codec.rs:443` is the cleanest seam; `db/src/database.rs` is high-value but risky because its 59 methods cross-call heavily.

### Caution shared by all findings

- All proposed splits are **file-level moves**, not behavior changes.
- Persisted formats are contracts: SQLite wire strings, vault CBOR, crypto container golden hex, provider metadata byte layout, bus protocol, error codes/kinds. Do not change a single byte.
- Public API paths must stay stable via `pub use` re-exports so `lib.rs` and external callers are unaffected.
- Moving a private helper into a child module requires `pub(super)`; test modules calling private helpers must stay in the parent or move with their helpers.
- Per `AGENTS.md`: one work unit at a time, failing test first where behavior is involved, full gate green, review, commit only after user approval. Never weaken, skip or delete a test to green a build.

---

## 2. Size inventory — all files over 400 lines

| File | Lines | Kind |
|---|---:|---|
| `crates/app/tests/core_bus.rs` | 2648 | test |
| `crates/ui-gpui/src/shell/tests.rs` | 2527 | test (in-crate) |
| `crates/storage/tests/pipeline.rs` | 862 | test |
| `crates/testkit/tests/contract_failures.rs` | 856 | test |
| `crates/storage/src/journal.rs` | 855 | source |
| `crates/app/src/state.rs` | 813 | source |
| `crates/app/tests/support/bootstrap.rs` | 807 | test helper (`include!`) |
| `crates/db/src/database.rs` | 801 | source |
| `crates/support/src/config.rs` | 758 | source |
| `crates/storage/src/upload.rs` | 748 | source |
| `crates/app/tests/commit_verification.rs` | 735 | test |
| `crates/app/src/files.rs` | 730 | source |
| `crates/provider-local/src/persist.rs` | 714 | source |
| `crates/app/tests/bootstrap_onboarding.rs` | 714 | test |
| `crates/db/src/records.rs` | 648 | source |
| `crates/app/src/accounts.rs` | 626 | source |
| `crates/vault/src/state.rs` | 625 | source |
| `crates/crypto/src/container.rs` | 606 | source |
| `crates/app/tests/bootstrap_restart_reconnect.rs` | 600 | test |
| `crates/ui-gpui/src/shell/boot_flow.rs` | 588 | source |
| `crates/app/src/vault_rebind.rs` | 567 | source |
| `crates/sync/src/rebase.rs` | 563 | source |
| `crates/app/src/journal_codec.rs` | 556 | source |
| `crates/provider-gdrive/src/provider.rs` | 533 | source |
| `crates/support/tests/support_micro_features.rs` | 526 | test |
| `crates/provider-local/src/factory.rs` | 520 | source |
| `crates/app/tests/common/mod.rs` | 520 | test helper |
| `crates/app/src/storage_adapters.rs` | 516 | source |
| `crates/storage/src/download.rs` | 497 | source |
| `crates/app/src/ops.rs` | 496 | source |
| `crates/app/tests/bootstrap_removal.rs` | 490 | test |
| `crates/app/src/config_file.rs` | 486 | source |
| `crates/storage/tests/journal.rs` | 484 | test |
| `crates/storage/src/transform.rs` | 468 | source |
| `crates/ui-gpui/src/shell/mutations.rs` | 450 | source |
| `crates/types/src/records.rs` | 444 | source |
| `crates/app/src/migration.rs` | 443 | source |
| `crates/ui-gpui/src/shell/commands.rs` | 437 | source |
| `crates/desktop/src/main.rs` | 437 | source (binary) |
| `crates/app/src/vault_flow.rs` | 432 | source |
| `crates/db/tests/micro_apply.rs` | 430 | test |
| `crates/db/src/apply.rs` | 423 | source |
| `crates/app/src/vault_rotation.rs` | 421 | source |
| `crates/vault/tests/replay_equivalence_and_totality.rs` | 405 | test |
| `crates/app/src/builder.rs` | 404 | source |
| `crates/types/src/unit_tests.rs` | 398 | test (in-crate) |

All other 485 files are at or under 400 lines and are not split candidates.

---

## 3. Part 1 — Split candidates (source files)

| File | Lines | Proposed split | Value | Seams |
|---|---:|---|---|---|
| `crates/storage/src/journal.rs` | 855 | `journal/mod.rs` + `upload_journal.rs`, `download_journal.rs`, `delete_journal.rs`, `relocation_journal.rs` | **HIGH** | 4 near-independent state machines at 27/337/487/629; only `CrashDecision` (19–26) shared |
| `crates/app/src/state.rs` | 813 | `state/credentials.rs` (25–185), `startup.rs` (279–445, 471–505), `session.rs` (447–673), `keys.rs` (275, 675–783) | **HIGH** | helper group + one large `impl CoreState`; `#[cfg(test)]` at 786 stays |
| `crates/db/src/database.rs` | 801 | `database/mod.rs` + `lifecycle.rs` (38–149), `vault_meta.rs` (150–294), `journal.rs` (296–436), `projection.rs` (437–500), `reservations.rs` (501–574), `meta_store.rs` (582–801) | **HIGH** | 59 methods cross-call heavily — most visibility churn |
| `crates/support/src/config.rs` | 758 | `config/wire.rs` (61–201), `fields.rs` (203–549), `resolve.rs` (684–742) | **HIGH** | wire structs / field-spec table / public getters; macro-friendly (see Part 2) |
| `crates/storage/src/upload.rs` | 748 | `upload/feed.rs` (75–202), `pieces.rs` (253–421), `orchestration.rs` (422–684), `control.rs` (685–748) | **HIGH** | feed → pieces → orchestration → control |
| `crates/app/src/files.rs` | 730 | `files/local_io.rs` (79–147), `mutations.rs` (154–305, 691–704), `upload.rs` (306–574), `download.rs` (575–690) | **HIGH** | command handlers split by operation |
| `crates/provider-local/src/persist.rs` | 714 | `persist/encode.rs` (49–198), `decode.rs` (200–485), `tests.rs` (487–714) | **HIGH** | encode/decode halves; byte layout is a contract |
| `crates/db/src/records.rs` | 648 | `records/wire.rs` (13–134), `accounts.rs` (136–292), `nodes.rs` (293–522), `parts.rs` (523–648) | **HIGH** | clean 3-entity split; wire macros apply (Part 2) |
| `crates/app/src/accounts.rs` | 626 | `accounts/connect.rs` (20–50, 127–139, 195–481), `removal.rs` (483–614) | **HIGH** | connect vs removal; shared helpers stay in parent |
| `crates/vault/src/state.rs` | 625 | `state/snapshot.rs` (73–141, 510–525), `apply.rs` (228–509) | **MED-HIGH** | `apply_operation` (251–479, 229 lines) stays whole |
| `crates/crypto/src/container.rs` | 606 | `container/header.rs` (19–176), `geometry.rs` (177–280), `streaming.rs` (360–497), `ranges.rs` (498–606) | **MEDIUM** | format/geometry/streaming/range; golden hex constrains |
| `crates/ui-gpui/src/shell/boot_flow.rs` | 588 | split command methods (5–154, 155–345) vs render methods (346–588) | MEDIUM | one `impl Workspace`, 23 methods |
| `crates/app/src/vault_rebind.rs` | 567 | `common.rs`, `pending.rs`, `key_state.rs`, `skipped.rs`, `session.rs` | MEDIUM | cohesive already; adds indirection |
| `crates/sync/src/rebase.rs` | 563 | `rebase/tree.rs` (53–154), `apply.rs` (239–563) | MEDIUM | keep decision logic pure |
| `crates/app/src/journal_codec.rs` | 556 | `journal_codec/key.rs` (443–483) | **HIGH** | cleanest seam in project — two independent formats at 443 |
| `crates/provider-gdrive/src/provider.rs` | 533 | optional `provider/http.rs` (34–202) | LOW | one type/trait impl; well under cap |
| `crates/provider-local/src/factory.rs` | 520 | `factory/controls.rs` (162–423) | MEDIUM | 15 fixture-control methods |
| `crates/app/src/storage_adapters.rs` | 516 | `storage_adapters/in_memory.rs` (18–108, test-only), `db_ports.rs` (110–279) | MEDIUM | two trait impls in one block |
| `crates/storage/src/download.rs` | 497 | `download/retry.rs` (145–216), `window.rs` (386–497) | MEDIUM | three clean seams, modest overage |
| `crates/app/src/ops.rs` | 496 | production only ~278 lines | LOW | mostly tests |
| `crates/app/src/config_file.rs` | 486 | optional `config_file/validation.rs` (191–305) | LOW | helpers tightly coupled via `warnings: &mut Vec` |
| `crates/storage/src/transform.rs` | 468 | `transform/objects.rs` (86–219), `container_transform.rs` (258–467) | MEDIUM | ports vs implementations |
| `crates/ui-gpui/src/shell/mutations.rs` | 450 | `impl Mutation` (20–74) vs `impl Workspace` (75–450) | MEDIUM | two impl blocks |
| `crates/types/src/records.rs` | 444 | `records/account.rs`, `node.rs` (incl. media), `part.rs`, `snapshot.rs` (incl. pending) + re-exports | MEDIUM | per-record clusters |
| `crates/app/src/migration.rs` | 443 | `migration/segment_upload.rs` (36–152), `naming.rs` (18–34, 154–162) | MEDIUM | self-contained upload struct |
| `crates/desktop/src/main.rs` | 437 | keep composition root; only optional `src/tests.rs` (162–437) | LOW | moving wiring inside `desktop` is allowed but pointless |
| `crates/ui-gpui/src/shell/commands.rs` | 437 | two methods only | LOW | see Part 2 — `submit` return value is dead |
| `crates/app/src/vault_flow.rs` | 432 | production only ~151 lines; rest is `#[cfg(test)]` | LOW | see Part 2 — four forwarding wrappers |
| `crates/db/src/apply.rs` | 423 | `apply/nodes.rs` (220–357), `parts.rs` (358–423) | MEDIUM | dispatch vs handlers |
| `crates/app/src/vault_rotation.rs` | 421 | optional `converge.rs` (25–125) | LOW-MED | phase machine stays whole |
| `crates/app/src/builder.rs` | 404 | optional `builder/app.rs` (274–404) | MEDIUM | builder vs `UnifsApp` |
| `crates/app/src/queries.rs` | 393 | optional `queries/source.rs` (17–156) | LOW-MED | just under target |
| `crates/provider-api/src/error.rs` | 381 | leave — contract-sensitive catalog | LOW | one cohesive macro-generated type |

---

## 4. Part 1 — Split candidates (test files)

Important: `crates/app/tests/*.rs` are separate integration-test **binaries**; each recompiles `common/mod.rs` (~520 lines) and any `include!` helpers (~807 lines). Splitting one file into N creates N binaries, changes test selectors from `file::test`, and requires repeating crate-level `#![allow(...)]` in each new file. `ui-gpui/src/shell/tests.rs` is an in-crate unit-test module — splitting it does **not** add binaries.

| File | Lines | Proposed split | Value | Seams |
|---|---:|---|---|---|
| `crates/app/tests/core_bus.rs` | 2648 | 7 files: `core_queries.rs`, `vault_lifecycle.rs`, `file_transfers.rs`, `restart_recovery.rs`, `journal_commit.rs`, `account_migration.rs`, `builder_edges.rs` | **HIGH** | behavior blocks at 131, 482, 1033, 1272, 1915, 2496; hoist shared helpers into `common/mod.rs` |
| `crates/ui-gpui/src/shell/tests.rs` | 2527 | `tests/mod.rs` + `boot.rs`, `files.rs`, `transfers.rs`, `security.rs`, `events.rs`, `settings.rs` | **HIGH** | screen-by-screen at 226, 810, 1239, 1744, 2299; maps 1:1 to `shell/*_view.rs` |
| `crates/storage/tests/pipeline.rs` | 862 | `pipeline_upload.rs`, `pipeline_download.rs`, `pipeline_encrypted.rs`, `pipeline_recovery.rs` | **MED-HIGH** | setup 1–138, then 139/349/422/582/675; hoist `run_upload` etc. into `tests/common/mod.rs` |
| `crates/testkit/tests/contract_failures.rs` | 856 | `contract_quirks.rs` (18–349 + tests 647–818), `contract_operation_failures.rs` (351–646 + test 819–856) | MEDIUM | two genuinely independent harness halves |
| `crates/app/tests/support/bootstrap.rs` | 807 | 4 `include!()` files: `bootstrap_factories.rs`, `bootstrap_credstores.rs`, `bootstrap_providers.rs`, `bootstrap_harness.rs` | LOW-MED | helper clusters at 25/214/488/747; no tests in this file |
| `crates/app/tests/commit_verification.rs` | 735 | leave — 8 tests share heavy `replay_cloud_state` machinery | LOW | under cap, highly cohesive |
| `crates/app/tests/bootstrap_onboarding.rs` | 714 | `bootstrap_credential_rotation.rs`, `bootstrap_fault_repair.rs`, `bootstrap_creation_atomicity.rs` | MEDIUM | three behavior clusters; each file needs the standard 6-line header |
| `crates/app/tests/bootstrap_restart_reconnect.rs` | 600 | `restart_restore.rs` (1–106 + 498–600), `locked_vault_repair.rs` (107–496) | MEDIUM | clean seam at 107 |
| `crates/app/tests/common/mod.rs` | 520 | leave — canonical shared-fixture boundary | LOW | splitting touches every consumer |
| `crates/app/tests/bootstrap_removal.rs` | 490 | leave — cohesive, under cap | LOW | splitting duplicates ~800 lines of `include!` |
| `crates/db/tests/micro_apply.rs` | 430 | `micro_apply_journal.rs` (1–144), `micro_apply_accounts.rs` (145–220), `micro_apply_nodes.rs` (221–430) | LOW-MED | 3 groups; helpers to existing `tests/fixtures/mod.rs` |
| `crates/vault/tests/replay_equivalence_and_totality.rs` | 405 | leave — 7 tests, shared `Script` harness ~180 lines | LOW | extraction cost exceeds benefit |
| `crates/types/src/unit_tests.rs` | 398 | at target; see Part 2 for ~62 lines of fixture duplication | LOW | in-crate test module |

Other test files (`support_micro_features.rs` 526, `storage/tests/journal.rs` 484, `trait_surface.rs` 375, `db/src/unit_tests.rs` 375, `streaming.rs` 374, `rebase_branches.rs` 372, etc.) are under 400 or have no clean seam — not split candidates.

---

## 5. Part 2 — Dead & reducible code (all non-test source)

### Group A — Truly dead, zero callers (safe deletions, ~39 lines)

| File:line | Item | Evidence |
|---|---|---|
| `crates/storage/src/upload.rs:685-694` | `flag_reason_for_error` | 0 callers; only definition + re-export `lib.rs:49` |
| `crates/storage/src/upload.rs:746-748` | `remaining_upload_parts` | 0 callers; only definition + re-export |
| `crates/app/src/config_file.rs:15` | `ConfigWarning::message()` | 0 uses (desktop reads `path`, `code`, `key` directly) |
| `crates/app/src/config_file.rs:96` | `load_config()` | 0 callers; `load_config_from` is used instead |
| `crates/provider-api/src/error.rs:283,318,333` | `ErrorContext::maximum()`, `page_size()`, `retry_after_ms()` | 0 method calls; public-API change (CAREFUL) |
| `crates/desktop/src/ports.rs:25-29` | `impl Default for DesktopIdentifiers` | 0 callers; private-to-crate binary |

No `#[allow(dead_code)]` hides real dead code; the two in `crates/desktop/src/profile.rs:6,8` are justified by mutually-exclusive feature variants.

### Group B — Safe simplifications (~30 lines)

- `crates/storage/src/upload.rs:230`, `crates/storage/src/download.rs:86` — `fn now(clock)` is just `Ok(clock.now()?)`; 9 call sites each can call `clock.now()?` directly.
- `crates/storage/src/upload.rs:356-363` + `388-395` — identical `journal.apply(PieceSent)` + `save()` block in Ok/Err retry branches; hoist.
- `crates/ui-gpui/src/shell/commands.rs:5-10,30,87` — `submit()` returns `Option<RequestId>` but all 23 callers discard it; change to `()`.
- `crates/vault/src/state.rs:596-604` — `accept_format_version` is a one-use forwarder; inline.
- `crates/db/src/apply.rs:30-49,304-306,415-417` — three identical `THUMBNAIL_MAX_BYTES` checks; one helper.
- `crates/app/src/files.rs:397` — redundant `media::detect_mime(&prefix)` after line 368.

### Group C — Internal dedup, no test changes (~200–300 lines)

**Highest automatic size cuts:**

| File:line | Finding | Savings |
|---|---|---:|
| `crates/support/src/config.rs:268-549` | 21 `FieldSpec` literals each repeat 10 numeric fields; one `field!` macro collapses 13 lines → 5 per spec | **~170** |
| `crates/support/src/config.rs:551-576` | `defaults()` duplicates all 20 default values in `FIELDS`; derive from `FIELDS` (keep public API) | ~24 |
| `crates/db/src/records.rs:13-126` | 7 enum `*_wire`/`*_from` pairs = 108 lines of the same 2-arm match; one macro generates both directions | **~70** |
| `crates/storage/src/journal.rs` | 8 `token()` methods (51–110, 347–381, etc.) repeat state→`&'static str` matches; macro from variant list | ~85 |
| `crates/app/src/vault_flow.rs:120-150` | four one-line forwarding wrappers; callers can call submodules directly | ~28 |
| `crates/db/src/records.rs:138-553` | `account_raw`/`node_raw`/`part_raw` row.get boilerplate + 4 identical `load_*` patterns | ~35 |
| `crates/db/src/database.rs:768-801` | `meta_text`/`meta_blob` identical query, `put_text`/`put_blob` identical SQL → generic helpers | ~13 |
| `crates/crypto/src/container.rs:281-299` | `take_u32/u64/16/19` → one `take<const N>` | ~8 |
| `crates/app/src/accounts.rs:100` + `queries.rs:190` | byte-identical `account_summary()`; delete one copy | ~11 |

Also: `quota_fields()` duplicated in `accounts.rs:92` and `vault_rebind.rs:99` (~7); `operation_from_request()` in `storage_adapters.rs:114` and `recovery.rs:87` (~6); mutex-lock boilerplate in `state.rs:61,85` vs `vault_rebind.rs:45` (~6); credential "restore previous" triplicated across `accounts.rs` and `vault_rebind.rs` (~15); `vault_rotation.rs:170-226` duplicated rotation-op setup (~15); 7 identical async retry loops across `storage` (~25); `provider-gdrive/src/provider.rs:70-93` duplicates `checked_body` (~10, SAFE); `provider-local/src/factory.rs:214-260` duplicates `arm_failure` setup (~10, SAFE).

**Contract warning:** SQLite wire strings, meta keys, vault state strings, crypto header/golden-hex bytes must stay byte-identical — keep literals in one table so golden tests still pin them.

### Group D — Test-only public APIs (~560 lines, do NOT simply `#[cfg(test)]` them)

Zero production callers, but consumed by **cross-crate integration tests** (`crates/*/tests/*.rs`). `#[cfg(test)]` only applies to the defining crate's own unit-test build, so gating them breaks compilation elsewhere. Removal requires first migrating those tests into in-crate unit tests (separate work units).

| File | Items | Savings |
|---|---|---:|
| `crates/storage/src/journal.rs` | `after_crash()` (~22 uses), `resume()` (~15 uses) | ~106 |
| `crates/storage/src/upload.rs` | `resume_part` + `FinishedPart`, `upload()` + `SliceSource` | ~114 |
| `crates/storage/src/transform.rs` | `encode`/`decode` trait API, `hash_bytes` | ~70 |
| `crates/storage/src/download.rs` | `download()` + `VecSink` | ~43 |
| `crates/db/src/database.rs` | `schema_version`, `commit_op`, `append_vault_op`, `apply`, `root_node` | ~48 |
| `crates/vault/src/state.rs` | `PendingOpsSummary` + 6 getters + `rotation_guard` + 3 getters | ~78 |
| `crates/crypto/src/container.rs` | `read_plaintext_range` | ~18 |

---

## 6. Part 2 — Dead & reducible code in test files

| File:line | Finding | Category | Risk | Savings |
|---|---|---|---|---:|
| `crates/types/src/unit_tests.rs:295-316` | `folder_rejects_mime_type` body is an exact copy of `folder_with_mime()` (272–292); replace with `assert!(folder_with_mime().validate_shape().is_err())` | REDUCIBLE | SAFE | ~19 |
| `crates/types/src/unit_tests.rs:102-117` | `part_record_rejects_zero_length` duplicates `sample_part(0)` (256–270) | REDUCIBLE | SAFE | ~13 |
| `crates/types/src/unit_tests.rs:158-181` | `node_name_rejects_non_nfc` inlines `NodeRecord` identical to `sample_file("e\u{0301}")` | REDUCIBLE | SAFE | ~18 |
| `crates/types/src/unit_tests.rs:339-355` | `part_provider_object_id_max_len` inlines `PartRecord` identical to `sample_part(1)` | REDUCIBLE | SAFE | ~12 |

No test is weakened, skipped or deleted — only duplicate literal construction is removed. Other large test files are analyzed in Part 1 for splitting; no other test-only dead code was found.

---

## 7. Work completed and what remains

### 7.1 Completed — source splits (Phase 1)

All 25 planned source work units plus 2 approved extras were implemented, gated, reviewed only insofar as the full gate and verification required, and committed — one work unit per commit. Every split was a verbatim move along an existing seam; public paths preserved with re-exports; no function deleted (specifically `flag_reason_for_error` and `remaining_upload_parts` in `upload/control.rs` were kept despite having zero callers).

| Original file | Resulting files |
|---|---|
| `storage/src/journal.rs` (855) | `journal/{mod,upload,download,delete,relocation}.rs` |
| `app/src/state.rs` (813) | `state/{mod,credentials,startup,session,keys}.rs` |
| `db/src/database.rs` (801) | `database/{mod,lifecycle,vault_meta,journal,projection,reservations,meta_store}.rs` |
| `support/src/config.rs` (758) | `config/{mod,wire,fields,resolve}.rs` |
| `storage/src/upload.rs` (748, extra) | `upload/{mod,feed,pieces,orchestration,control}.rs` |
| `app/src/files.rs` (730) | `files/{mod,local_io,mutations,upload,download}.rs` |
| `provider-local/src/persist.rs` (714) | `persist/{mod,encode,decode,tests}.rs` |
| `db/src/records.rs` (648) | `records/{mod,wire,accounts,nodes,parts}.rs` |
| `app/src/accounts.rs` (626) | `accounts/{mod,connect,removal}.rs` |
| `vault/src/state.rs` (625) | `state/{mod,snapshot,apply}.rs` |
| `crypto/src/container.rs` (606) | `container/{mod,header,geometry,streaming,ranges}.rs` |
| `app/src/vault_rebind.rs` (567) | `vault_rebind/{mod,common,pending,key_state,skipped,session}.rs` |
| `sync/src/rebase.rs` (563) | `rebase/{mod,tree,apply}.rs` |
| `app/src/journal_codec.rs` (556 → 520 → ~65, two units) | `journal_codec/{mod,key,storage}.rs` |
| `provider-gdrive/src/provider.rs` (533) | `provider/{mod,http}.rs` |
| `provider-local/src/factory.rs` (520) | `factory/{mod,controls}.rs` |
| `app/src/storage_adapters.rs` (516) | `storage_adapters/{mod,in_memory,db_ports}.rs` |
| `storage/src/download.rs` (497) | `download/{mod,retry,window}.rs` |
| `storage/src/transform.rs` (468) | `transform/{mod,objects,container_transform}.rs` |
| `ui-gpui/src/shell/{mutations,boot_flow}.rs` | added `shell/{mutation,boot_render}.rs` |
| `types/src/records.rs` (444) | `records/{mod,account,node,part,snapshot}.rs` |
| `app/src/migration.rs` (443) | `migration/{mod,naming,segment_upload}.rs` |
| `db/src/apply.rs` (423) | `apply/{mod,nodes,parts}.rs` |
| `app/src/builder.rs` (404) | `builder/{mod,app}.rs` |
| `app/src/queries.rs` (393) | `queries/{mod,source}.rs` |

**Result:** no production source file exceeds the 800-line hard cap. The only file still above 800 lines is the in-crate test module `ui-gpui/src/shell/tests.rs` (2527).

### 7.2 Remaining source files above 400 lines (all intentionally kept)

| File | Lines | Reason |
|---|---:|---|
| `app/src/ops.rs` | 496 | mostly tests; production portion ~278 |
| `app/src/config_file.rs` | 486 | validation helpers tightly coupled through `warnings: &mut Vec` |
| `journal_codec/storage.rs` | 441 | single cohesive codec; splitting encode/decode costs more than it saves |
| `ui-gpui/src/shell/commands.rs` | 437 | one 345-line `apply_request_event` method — no seam |
| `desktop/src/main.rs` | 437 | intentional composition root; only `desktop` wires crates together |
| `app/src/vault_flow.rs` | 432 | nine thin dispatchers; production ~151, rest `#[cfg(test)]` |
| `app/src/vault_rotation.rs` | 421 | one phase machine; splitting it is a function refactor, not a file move |

### 7.3 Phase 2 — test-file splits (completed)

Per the user's additional rule, **no test module remains inside an implementation file**: all 30+ inline `#[cfg(test)] mod tests { … }` blocks in `src/` were extracted into sibling `tests.rs` files (commits `b9ded3a`, `ba792b4`, `c16718d`, `ef92ee0`). The large test files were then split into behavior modules (commits `6b4686a`, `ed7fcc4`, `0e387ba`, `fdfc9f5`, `2076056`, `b1aca2c`, `c7387b5`). Shared helpers stay in each test crate root; group files use `use super::*;` plus explicit imports where needed. Every split kept the test count at **1877** and the full gate green. Splitting a `tests/*.rs` file creates additional module paths but not extra binaries (files in subdirectories with `#[path]`); CI test selectors changed, e.g. `core_bus::vault_lifecycle::…`.

Remaining test files above 400 lines are the LOW-priority items originally marked "leave": `commit_verification.rs` (735, cohesive shared machinery), `support_micro_features.rs` (526), `common/mod.rs` (520, canonical shared-fixture boundary), `bootstrap_removal.rs` (494), `storage/tests/journal.rs` (484), `db/tests/micro_apply.rs` (430), `vault/tests/replay_…rs` (405). The original table is kept below for reference.

| File | Lines | Proposed split | Value |
|---|---:|---|---|
| `ui-gpui/src/shell/tests.rs` | 2527 | `tests/mod.rs` + `boot.rs`, `files.rs`, `transfers.rs`, `security.rs`, `events.rs`, `settings.rs` (in-crate — no new binaries) | HIGH |
| `app/tests/core_bus.rs` | 2648 | 7 files: `core_queries`, `vault_lifecycle`, `file_transfers`, `restart_recovery`, `journal_commit`, `account_migration`, `builder_edges` | HIGH |
| `storage/tests/pipeline.rs` | 862 | `pipeline_upload/down...` 4 files; hoist `run_upload` into `tests/common/mod.rs` | MED-HIGH |
| `testkit/tests/contract_failures.rs` | 856 | `contract_quirks.rs` + `contract_operation_failures.rs` | MEDIUM |
| `app/tests/support/bootstrap.rs` | 807 | 4 `include!()` helper files (no tests in this file) | LOW-MED |
| `app/tests/commit_verification.rs` | 735 | leave — cohesive, shared heavy machinery | LOW |
| `app/tests/bootstrap_onboarding.rs` | 714 | 3 behavior files | MEDIUM |
| `app/tests/bootstrap_restart_reconnect.rs` | 600 | `restart_restore.rs` + `locked_vault_repair.rs` | MEDIUM |
| `support/tests/support_micro_features.rs` | 526 | under/near target | LOW |
| `app/tests/common/mod.rs` | 520 | canonical shared-fixture boundary — leave | LOW |
| `app/tests/bootstrap_removal.rs` | 490 | cohesive — leave | LOW |
| `storage/tests/journal.rs` | 484 | under target | LOW |
| `db/tests/micro_apply.rs` | 430 | optional 3-way split | LOW-MED |
| `vault/tests/replay_equivalence_and_totality.rs` | 405 | shared `Script` harness — leave | LOW |

### 7.4 Dead-code / reducible work still pending (not authorized)

The audit's dead-code findings were **not** acted on, except that no function was deleted during the splits. These remain open and each needs its own work unit and approval:

- **Group A (truly dead, ~39 lines):** `ConfigWarning::message()` and `load_config()` in `app/config_file.rs`; three `ErrorContext` getters in `provider-api/error.rs`; `impl Default for DesktopIdentifiers` in `desktop/ports.rs`. (Two `upload.rs` dead functions were explicitly kept by user instruction.)
- **Group B (safe simplifications, ~30 lines):** redundant `now()` wrappers in `storage`, duplicated `PieceSent` apply+save, `accept_format_version` inline, `THUMBNAIL_MAX_BYTES` helper, `Workspace::submit` return value.
- **Group C (internal dedup, ~200–300 lines):** biggest wins are macro-ifying `support/config/fields.rs` `FIELDS` table (~170 lines) and deriving `defaults()` from it (~24), macro-ifying `db/records/wire.rs` enum pairs (~70), and macro-ifying `storage/journal.rs` `token()` methods (~85). All contract-sensitive numbers/strings must stay byte-identical.
- **Group D (~560 lines):** test-only public APIs in journal/upload/transform/download/database/vault/crypto crates. Do **not** add `#[cfg(test)]` — they are used by cross-crate integration tests. Would require migrating those tests first.
- **Test fixture dedup (~62 lines):** `types/src/unit_tests.rs` four tests duplicate the shared fixtures `sample_part`, `sample_file`, `folder_with_mime`; safe to replace with fixture calls, no test weakened.

---

## 8. Global risks

**Note on references:** all `file:line` locations in sections 1–6 describe the tree as it was at audit time (before the splits). Current paths are listed in section 7.1; the moved code itself is unchanged apart from `pub(super)` visibility and import adjustments.

1. Each new `tests/*.rs` is a new binary recompiling `common/mod.rs` + `include!` helpers (~1300 lines in `app`). Test selectors change from `file::test`; CI filters must be updated.
2. Test helpers defined locally must be moved or duplicated — never silently weakened.
3. Crate-level `#![allow(...)]` lint attributes must be repeated in each new integration-test file.
4. `pub(crate)` facade re-exports needed for `state`, `storage_adapters`, `vault_rebind`, `recovery`, `accounts`, `journal_codec`; private helpers promoted to `pub(super)`.
5. Test modules calling private helpers (`state.rs:786`, `accounts.rs:617`, `files.rs:706`, `journal_codec.rs:485`) must stay with their helpers.
6. No new dependencies or crates; `ui-gpui` still talks to core only through the bus; gpui-kit component usage unchanged.
7. Full gate after each work unit: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo nextest run --workspace --all-targets`, `cargo deny check`, `bash scripts/check-dependency-rules.sh`.

---

## 9. Final verification and commit record

Branch: `feat/local-provider-profile-isolation` (48 commits ahead of `main` at `3d88e36`; 38 of them are this refactor campaign — 25 planned + 2 extra + 11 test-file work units).

### Final gate (green)

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo nextest run --workspace --all-targets` | 1877 passed, 0 skipped |
| `cargo deny check` | advisories / bans / licenses / sources ok |
| `bash scripts/check-dependency-rules.sh` | OK |
| `cargo check -p desktop --features dev-local-provider --all-targets` | pass |

### Commit record (oldest first)

| Commit | Work unit |
|---|---|
| `e2f45e6` | split key journal codec into submodule |
| `1340f83` | split storage journal state machines |
| `42b41a1` | split db record codecs |
| `6bbc35a` | split types record definitions |
| `bac68e9` | split storage transform implementations |
| `2a81db7` | split db journal projection handlers |
| `ffc028b` | split download retry and window logic |
| `0e39303` | split Drive HTTP helpers |
| `40acf39` | split local fixture controls |
| `fd61c81` | split rebase tree and apply logic |
| `3adf85f` | split crypto container format |
| `2b732f0` | split vault snapshot and apply logic |
| `0bc28b8` | split config wire format and field table |
| `4400748` | split provider-local metadata codec |
| `9841502` | split app core state |
| `f46fedd` | split app file operations |
| `14dc6a6` | split account connect/removal flows |
| `61cd050` | split app storage adapters |
| `6ef6884` | split migration helpers |
| `76ce9e0` | split recovery operations |
| `b62414d` | split app runtime from builder |
| `45d4f48` | split query source adapters |
| `01c566e` | split credential rebind phases |
| `33a36c9` | split shell mutation and boot render helpers |
| `7213537` | split database lifecycle and meta helpers |
| `ad6e224` | split storage journal codec into submodule (extra) |
| `6d2093e` | split upload pipeline into submodules (extra) |
| `b9ded3a` | move app inline unit tests into separate files |
| `ba792b4` | move ui-gpui inline unit tests into separate files |
| `c16718d` | move desktop inline unit tests into separate files |
| `ef92ee0` | move remaining inline unit tests into separate files |
| `6b4686a` | split shell test suite into screen modules |
| `ed7fcc4` | split core bus integration suite |
| `0e387ba` | split storage pipeline integration suite |
| `fdfc9f5` | split testkit contract failure suite |
| `2076056` | split shared bootstrap helper into include files |
| `b1aca2c` | split bootstrap onboarding suite |
| `c7387b5` | split restart reconnect suite |

### Files left intentionally untracked

`design/`, `opencode.json` (pre-existing local tooling artifacts). This report lives in `reports/`.
