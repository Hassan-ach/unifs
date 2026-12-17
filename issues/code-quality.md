# Code quality

Prefix `CQ`. Contracts, lint gaps, dead code and maintainability. The broad test-module lint allowances are already tracked in `KNOWN_ISSUES.md` #8 (see [known-issues.md](known-issues.md)).

---

### CQ-01 · MEDIUM · open · E2
**wasm-only client uses `.unwrap()` on mutex locks, hidden from CI**

- **Where:** `crates/ipc/src/browser_client.rs:188,206,228,235`
- **Evidence:** violates the workspace `unwrap_used = "deny"` lint; it passes only because the wasm32 target is not linted in CI. A poisoned lock panics the web client.
- **Fix:** map poisoning to `IpcdError::Protocol` as the native client does, or use `parking_lot`.

---

### CQ-02 · LOW · fixed · E2
**`ProviderTimestamp` `Ord` is inconsistent with derived `Eq`**

- **Where:** `crates/types/src/time.rs:61-77`
- **Evidence:** two values that parse to the same millis but differ in `original_string` compare `Equal` yet are not `Eq`, violating the `Ord` contract; they can collapse distinct entries in ordered collections.
- **Fix:** tie-break on `original_string`.
- **Fix applied:** `Ord` now ties on `original_string` when the parsed instants are equal (`crates/types/src/time.rs`). Verified by `provider_timestamp_order_agrees_with_equality`, which failed before the fix (`left: Equal, right: Equal` on a pair that is not `Eq`). `cargo test -p types` passes.

---

### CQ-03 · LOW · open · E2
**Duplicated magic constants that can drift**

- **Where:** segment-size ceiling 16 MiB in `crates/crypto/src/container/mod.rs:13`, `crates/types/src/config.rs:47`, `crates/types/src/vault_op.rs:176`; Argon2 bounds duplicated in `crates/support/src/config/fields.rs:70-112` and hard-coded again in `argon2_bounds` at `crates/support/src/config/mod.rs:198-200` (the `_config` argument is ignored).
- **Fix:** one source of truth per constant.

---

### CQ-04 · LOW · open · E2
**Dead retry-revision fields in sync**

- **Where:** `crates/sync/src/envelope.rs:72-84`, `crates/sync/src/revision.rs:63-75`
- **Evidence:** `retry_revision` is computed but no caller consumes it.
- **Fix:** wire it into the retry loop or remove it.

---

### CQ-05 · LOW · open · E2
**CBOR canonical ordering deviates from RFC 8949 for mixed/length-varying keys**

- **Where:** `crates/vault/src/cbor.rs:54-59`
- **Evidence:** text keys are sorted by raw bytes while other keys are sorted by encoded bytes. Self-consistent, but not interoperable with standard deterministic CBOR.
- **Fix:** sort by encoded key bytes everywhere.

---

### CQ-06 · LOW · open · E2
**Upload checksum verification is skipped when the provider reports none**

- **Where:** `crates/storage/src/verify.rs:121-126`
- **Evidence:** only the size is checked in that case, silently. Defensible, but the weaker guarantee is invisible.
- **Fix:** log or flag the reduced verification level.

---

### CQ-07 · LOW · open · E2
**Cancellation flags are decorative in transfer retry loops**

- **Where:** `crates/storage/src/upload/pieces.rs:73`, `crates/storage/src/download/retry.rs:63`
- **Evidence:** fresh `CancelFlag::new()` values are never connected to the user's cancel flag, so cancellation only takes effect between retries, never mid-transfer.
- **Fix:** thread the real operation cancel flag into the retry helpers.
- **Note:** `docs/src/concepts/transport.md:83` documents that retry delays ignore `CancelRetry`; this is the same family of limitation, not fully covered.

---

### CQ-08 · LOW · open · E2
**Folder-listing race in the file browser**

- **Where:** `crates/ui-nsh/src/components/file_browser/actions.rs:59-77`
- **Evidence:** `load_folder` spawns a query and writes `entries` when it returns, with no generation token (unlike the search path at `:35-57`). Rapid navigation can display the previous folder's listing under the new folder's breadcrumb.
- **Fix:** use the same generation-token pattern as `run_search`.
