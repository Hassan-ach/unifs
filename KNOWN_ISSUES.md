# Known Issues

These are non-blocking findings recorded after the final review of code HEAD `aa764f5`. The two HIGH maintainability findings were resolved by the modularization completed through `052e134`: `vault_flow.rs` is now 432 lines and every command entry point in that file is under 50 lines. The remaining items below are maintenance debt; none is a known correctness or security defect.

## Medium

### Several implementation functions still exceed the 50-line guideline

- **Where:** `crates/unifs-app/src/vault_rotation.rs:140` (`rotate_inner`, 287 lines), `vault_create.rs:85` (`prepare_fresh_vault`, 193 lines), `vault_recovery.rs:281` (`prepare_recovery_unlock`, 86 lines), `vault_recovery.rs:93` (`change_password`, 80 lines), `vault_rebuild.rs:140` (`prepare_rebuild`, 79 lines), and others.
- **Issue:** The modularization removed the oversized functions from `vault_flow.rs` but did not split the new implementation functions themselves. The file-size and command-facade goals are met, but these phase implementations remain larger than AGENTS.md suggests.
- **Suggested fix:** Split the dominant functions into phase helpers in follow-up work units; no behavior change is needed.

### Failed vault object cleanup errors are discarded

- **Where:** `crates/unifs-app/src/vault_create.rs:74,77,270,273`.
- **Issue:** Cleanup after a failed vault initialization/rebuild uses `let _ = store.delete(object).await`. If cleanup fails, orphaned vault/recovery objects remain in the provider with no diagnostic.
- **Suggested fix:** Log the cleanup error so operators can identify and remove orphaned objects.

### Mock state decoder accepts trailing bytes

- **Where:** `crates/unifs-provider-mock/src/persist.rs:201-221`.
- **Issue:** `decode()` validates magic, version, truncation, account uniqueness, and counter bounds, but does not require the reader to be fully consumed. A corrupt or partially appended state file is treated as valid. This is a dev-only persisted format, so risk is low.
- **Suggested fix:** Validate full buffer consumption. This changes a persisted-format acceptance rule and needs explicit approval plus a migration/compatibility test.

### Mock state writes happen on any mutable borrow and hold the mutex during I/O

- **Where:** `crates/unifs-provider-mock/src/state.rs:311-338`.
- **Issue:** `DerefMut` always sets `dirty = true`, so even a mutable borrow that changes nothing triggers a full encode-and-rename. `Drop` then performs filesystem I/O while still holding the mutex, blocking other threads.
- **Suggested fix:** Set `dirty` explicitly at mutation sites, or snapshot and compare in `Drop` before writing.

### Dev mock uses direct filesystem I/O

- **Where:** `crates/unifs-provider-mock/src/factory.rs:88,104` and `crates/unifs-provider-mock/src/persist.rs:30`.
- **Issue:** `build_dev_factory_with_reporter` and `write_atomic` call `std::fs::*` directly instead of using an injected filesystem port. This is acceptable while the crate is dev-only and feature-gated, but it is a boundary violation if the mock is ever promoted beyond debug builds.
- **Suggested fix:** Route filesystem access through an injected port if the mock becomes production-reachable.

## Low

### Display identifier comparison normalizes twice and uses lowercase

- **Where:** `crates/unifs-app/src/accounts.rs:52`.
- **Issue:** `same_display_identifier` calls `normalize_nfc(normalize_nfc(left).to_lowercase())`; the inner normalization is redundant. `to_lowercase()` is also not full Unicode case folding, so some distinct identifiers may still compare differently than intended.
- **Suggested fix:** Use one NFC pass after case normalization, and evaluate whether full Unicode case folding is required by the identity contract.

### Mock config comment says the setting is ignored in normal builds

- **Where:** `config.toml.example:60`.
- **Issue:** The comment says `[mock]` is ignored in normal builds, but those values are still parsed and validated; bad values emit `support.config.*` warnings.
- **Suggested fix:** Reword to “unused (but validated) in normal builds”.

### Desktop restart test asserts after cleanup

- **Where:** `crates/unifs-desktop/src/main.rs:460-465`.
- **Issue:** The final `assert_eq!` runs after `RemoveAccount`; if it fails, `drop(relaunched)` and `remove_dir_all(base)` are skipped and a temporary directory leaks.
- **Suggested fix:** Move the assertion before cleanup.

### Test crates use broad lint allowances

- **Where:** `crates/unifs-app/tests/bootstrap_onboarding.rs`, `bootstrap_removal.rs`, `bootstrap_restart_reconnect.rs`, and `connect_rollback.rs`.
- **Issue:** Crate-level `#![allow(dead_code, unused_imports)]` hides unused helpers in shared test modules and weakens the lint signal.
- **Suggested fix:** Review shared helpers and narrow or remove those allowances where possible.
