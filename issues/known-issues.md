# Known issues

Prefix `KNOWN`. Mirror of the entries in [`KNOWN_ISSUES.md`](../KNOWN_ISSUES.md), with evidence and verification added. Status is `known` unless noted.

> **File-level note (resolved):** the header used to say "Count: 6 open issues (1 medium, 5 low)" while listing seven entries. #19 has since been removed as stale, so the count and the six listed entries (#1, #4, #8, #9, #10, #20) now agree. Numbering stays non-contiguous because fixed entries are deleted by policy.

---

### KNOWN-01 · MEDIUM · known · E2
**Implementation functions remain far above a reviewable size** (`KNOWN_ISSUES.md` #1)

- **Where:** `crates/app/src/vault_rotation/rotate.rs:34` (`rotate_inner` ~275 lines), `crates/app/src/vault_recovery/unlock.rs:16` (`prepare_recovery_unlock` 86), `crates/app/src/vault_recovery/password.rs:11` (`change_password` 80), `crates/app/src/vault_rebuild.rs:136` (`prepare_rebuild` 79)
- **Evidence:** the file-size and command-facade cleanup did not split these phase implementations.
- **Verify:** `cargo clippy` does not flag them; the check is review-time line counts.
- **Fix:** extract phases into named steps with tests per step; no behavior change needed.

---

### KNOWN-02 · LOW · known · E2
**Mock state writes on any mutable borrow and blocks other threads during I/O** (`KNOWN_ISSUES.md` #4)

- **Where:** `crates/provider-local/src/state.rs:311-316` (`dirty = true` on every `DerefMut`), `:320+` (`Drop` does filesystem I/O while `StateGuard` still owns the `MutexGuard` declared at `:293`)
- **Evidence:** a mutable borrow that changes nothing triggers a full encode-and-rename; the persist happens under the lock.
- **Fix:** set `dirty` explicitly at mutation sites (or snapshot and compare before writing), and drop the guard before I/O.
- **Still present:** yes (re-confirmed by the memory audit).

---

### KNOWN-03 · LOW · known · E2
**Test crates use broad lint allowances** (`KNOWN_ISSUES.md` #8)

- **Where:** `crates/app/tests/bootstrap_onboarding.rs:2`, `bootstrap_removal.rs:2`, `bootstrap_restart_reconnect.rs:2` (`#![allow(dead_code, unused_imports)]`); `crates/app/tests/common/mod.rs:2`, `connect_rollback.rs:2`, `crates/protocol/tests/common/mod.rs:1`, `crates/provider-gdrive/tests/common/mod.rs:1`, `crates/crypto/tests/fixtures/mod.rs:1`, `crates/media/tests/common/mod.rs:1`, `crates/vault/tests/fixtures/mod.rs:1`, `crates/db/tests/fixtures/mod.rs:1` (`#![allow(dead_code)]`)
- **Evidence:** unused helpers in shared test modules are hidden and the lint signal is weakened; other test allowances are narrow clippy allows.
- **Fix:** narrow or remove where possible.
- **Still present:** yes.

---

### KNOWN-04 · LOW · known · E2
**Rotation convergence limit is hard-coded** (`KNOWN_ISSUES.md` #9)

- **Where:** `crates/app/src/vault_rotation/snapshot.rs:12` (`MAX_ROTATION_CONVERGENCE: u32 = 8`), used at `:96`
- **Note:** the entry used to cite `snapshot.rs:25`; `KNOWN_ISSUES.md` now points at `:12`.
- **Evidence:** named const rather than an inline literal, but still not configuration-driven.
- **Fix:** move it into `AppConfig` with validation.
- **Still present:** yes.

---

### KNOWN-05 · LOW · known · E2
**HTTP-date form of `Retry-After` is ignored** (`KNOWN_ISSUES.md` #10)

- **Where:** `crates/provider-gdrive/src/error_map.rs:46-53` (parses only `text.trim().parse::<u64>()`), `:83` (`storageQuotaExceeded` drops retry-after)
- **Evidence:** an RFC 7231 HTTP-date value is silently dropped, so the retry delay is lost.
- **Verify:** unit test feeding an HTTP-date `Retry-After` and asserting the parsed delay; today it is `None`.
- **Fix:** parse both forms with an HTTP-date parser.
- **Still present:** yes.

---

### KNOWN-06 · LOW · **stale** · E1
**Event poller busy-waits at 50 ms intervals** (`KNOWN_ISSUES.md` #19, now removed)

- **Where:** `crates/ipc/src/connection/client.rs` (entry said `:53-54`)
- **Evidence:** the poller now awaits `event_receiver.next()`; commit `507a95d` ("wake-on-event poller") replaced the sleep-based loop. There is no `sleep` in `crates/ipc/src` at all.
- **Verify:** `rg -n 'sleep' crates/ipc/src` → no matches (run on 2026-12-17).
- **Fix applied:** the entry was deleted from `KNOWN_ISSUES.md`. The remaining polling is UI-side and is tracked separately (PERF-12, IPC-03). The *new* poller bug (exit on `Full`) was IPC-04 and is fixed.

---

### KNOWN-07 · LOW · known · E2
**`ConnectionGuard::drop` spins up to 50 times under lock contention** (`KNOWN_ISSUES.md` #20)

- **Where:** the entry used to say `crates/ipc/src/server.rs`; `KNOWN_ISSUES.md` now points at the retry loop in `crates/ipc/src/connection/guard.rs:11-33`
- **Evidence:** `Drop` retries `try_lock()` up to 50 times with `std::thread::yield_now()` between attempts; under contention this delays task cleanup and keeps connection slots occupied longer.
- **Fix:** replace the spin with a bounded blocking lock, or restructure so `Drop` does not need the lock.
- **Still present:** yes.
