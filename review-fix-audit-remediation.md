# Review: `fix/audit-remediation` vs `main`

Informational only — findings were not acted on and no source files were modified.

- Base: merge-base `802f3cfe`
- Scope: 32 commits, ~5,090 insertions / 747 deletions across 84 files
- Areas: streaming upload/download, incremental container codec, credential rotation, journal/idempotency, Drive error mapping, config limits
- Original verdict: Do not merge yet — 4 confirmed High findings plus 2 spec conflicts that must be resolved explicitly
- Current status: all four High findings fixed, both spec conflicts resolved, the requested medium items fixed or covered, and the ledger verified at HEAD. Merge waits only on the user's Linux smoke test

## Remediation status (branch `feat/unifs-ui-gpui`)

| Item | Status | Evidence |
| --- | --- | --- |
| High 1 — recovery confirmation deletes the only set | fixed | `confirm_recovery_keys` accepts only `new_copies_uploaded` and verifies every new lookup exists; `core_bus::a_failed_recovery_upload_keeps_the_old_set_usable` |
| High 2 — mutation idempotency not durable | fixed | completion reads and writes are checked; lock or store failures surface as `app.database.unavailable`; `ops::tests::a_completion_read_error_fails_instead_of_replaying`, `ops::tests::a_completion_write_error_replaces_the_terminal_event` |
| High 3 — quota errors carry Retry-After | fixed | `storageQuotaExceeded` maps to `provider.quota_exceeded` with no retry-after; `userRateLimitExceeded`/`rateLimitExceeded` and 429 stay `provider.rate_limited` and keep it; `dailyLimitExceeded`/`teamDriveFileLimitExceeded` and the escalation now map to `provider.daily_limit` (kind QuotaExceeded) with the escalated one-hour retry-after, and the UI has a separate message; `storage_quota_ignores_retry_after_while_rate_limits_keep_it` |
| High 4 — internal command queue unbounded | fixed | the worker queue is bounded to the ingress capacity (`with_bus_capacity`, default 64), so the ingress fills and `CoreHandle::submit` returns `protocol.bus.command.full`; `dispatch::tests::the_command_worker_is_bounded_by_the_ingress_capacity`, `core_bus::the_command_queue_backpressures_to_the_bus` |

## Verification at HEAD

- Tests: 1736/1736 pass; fmt, clippy `-D warnings`, dependency rules and `cargo deny check` pass.
- Coverage (`cargo llvm-cov --workspace --all-targets`, CARGO_INCREMENTAL=0): 89.97% lines, 88.90% functions, 87.09% regions; no branch instrumentation.
- `cargo audit`: 928 dependencies, 0 vulnerabilities, 9 unmaintained warnings (chrono, instant, paste, rustls-pemfile, rustybuzz, ttf-parser, zbus_names, zvariant, zvariant_derive); all transitive, no fixed upgrade, allowed by the advisory policy.

## Checks run (all green)

| Check | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo nextest run --workspace --all-targets` | 1608/1608 pass |
| `cargo llvm-cov --workspace --all-targets` | 86.82% lines / 89.35% funcs / 90.49% branches |
| `cargo deny check`, `cargo audit`, dependency-rules, `git diff --check` | pass |
| Added production `unsafe`/`unwrap`/`expect`/`panic`/comments/rustdoc/spec citations / ignored tests / lint allows | none |

## High — confirmed defects

1. **Recovery confirmation can delete the only valid recovery set.** `crates/unifs-app/src/vault_flow.rs:858` accepts journal state `"generated"`, then `:862-865` deletes previous recovery lookups — before the upload loop at `:830-833` has necessarily produced new copies. A stale/early `ConfirmRecoveryKeysSaved` after a crash at `generated` leaves lookups pointing at missing objects (lockout). `technical-spec.md:383-384` and `specs/unifs-app.md:341-343` require confirmation only at `new_copies_uploaded`. Introduced by this branch. **Fix:** accept only `new_copies_uploaded` and verify new objects exist before deleting old ones.

2. **Mutation idempotency is not durable.** `crates/unifs-app/src/ops.rs:187-195` swallows `record_command_completion` results; `:88-102` uses `db.command_completed(...).unwrap_or(false)` and ignores lock failures. A mutation can return success with no completion row, so a replay after restart re-executes it. Contradicts `technical-spec.md:183` and `specs/unifs-app.md:217`. **Fix:** propagate DB/clock errors in terminal handling; fail closed on replay reads.

3. **`storageQuotaExceeded` now carries server `Retry-After`.** `crates/unifs-provider-gdrive/src/error_map.rs:1134` passes `retry_after_ms` into `quota_exceeded`; `unifs-support/src/retry.rs:64` retries when it is present. `specs/unifs-provider-gdrive.md:343` explicitly says "no retry-after; account full". Full accounts will now be retried/delayed. **Fix:** `Error::quota_exceeded(None)` for that reason only; keep retry-after for rate limits.

4. **Internal command queue is unbounded.** `crates/unifs-app/src/dispatch.rs:42-43` uses `async_channel::unbounded` behind the bounded ingress (`builder.rs:182`). `serve` drains ingress and immediately re-queues, so the configured `command_capacity` no longer bounds accepted work. Eviction intentionally keeps running operations (`ops.rs:121-139`, test asserts `MAX_OPERATIONS + 1`), so the registry is not a backstop. **Fix:** bound the worker channel or feed the worker directly from `command_receiver`.

## Spec conflicts — resolved

**A — resolved:** forbidden delete now follows section 7 (`provider.delete.not_found`, warn-logged); only 401 maps to `provider.auth.expired`. Section 4.3 corrected; code, fixture and wiremock tests updated.

**B — resolved:** storage section 6.7 wins. `read_plaintext_range_stored` decrypts only the covering segments from a partial stored slice; storage fetches the header and only the covering stored ranges through provider range reads. Full-object buffering removed. Specs for crypto and storage updated; regression test `an_encrypted_range_download_fetches_only_covering_bytes`.

**A (closed). Forbidden-delete mapping is contradictory in `specs/unifs-provider-gdrive.md`.**
- §4.3:131 (changed this branch): "A 403 with `insufficientPermissions` or `forbidden` is mapped to `provider.auth.expired` with a warn-level log; the object still occupies quota".
- §7:344: "`403 | insufficientPermissions or forbidden | delete | provider.delete.not_found, warn-logged | NotFound`"; §7:417 and §14:467 repeat the old expectation.
- Code and fixture implement `auth.expired`. Options: (a) make §7 authoritative → revert code/fixture, re-hiding quota-occupying objects; (b) make §4.3 authoritative → update §7:344/417/467 and the test, surfacing auth failure on delete. **Recommendation:** (b), matching the branch's stated intent and the security rationale.

**B. Partial-read input size.** `specs/unifs-storage.md:337`: "A partial read buffers the covering parts, decodes only the requested plaintext range"; §4.2:111 says only overlapping parts appear. `specs/unifs-crypto.md:161` requires `read_plaintext_range` input where "object length equals the exact stored size". Code (`download.rs:251,312-313,347`) discards the range plan and buffers every part, satisfying crypto but not storage. Options: (a) keep full buffering and amend storage §4.2/§6.7; (b) relax the crypto precondition for sparse input; (c) add a crypto range API over covering segments with explicit offsets. **Recommendation:** (c) if bounded range reads are a goal, otherwise (a) documented explicitly.

## Medium — remediation status

| Item | Status | Evidence |
| --- | --- | --- |
| Poisoned query locks read as empty state | fixed | `QuerySource` returns `Result`; poisoned locks fail with `app.database.unavailable`; `queries::tests::a_poisoned_query_lock_is_an_error_not_empty_state` |
| Applied upload journal decode errors ignored | fixed | recovery decodes an applied upload journal with `?` and fails as `storage.journal.store`, leaving the entry applied; `core_bus::an_undecodable_applied_journal_fails_recovery` |
| Upload cleanup failures swallowed | fixed | orphan-part delete and journal abort failures are warn-logged with codes; leftovers stay reachable by recovery and the orphan scan |
| Download range plan discarded | fixed | conflict B: storage fetches only the planned covering ranges |
| Test gaps | fixed | rotated-credential persistence and failure (`state::tests`, `token_refresh_lifecycle::a_failed_credential_persist_fails_the_refresh`); source failure and temp cleanup (`core_bus::a_missing_upload_source_fails_without_creating_a_node`, `core_bus::a_failed_download_sink_removes_the_temp_file`); v1→v2 migration with data (`db::unit_tests::a_version_one_database_migrates_with_its_data`); vault limits in ranges and defaults (`config_ranges`, `default_values.txt`); Retry-After end-to-end (`token_refresh_lifecycle::a_retry_after_header_reaches_the_provider_error`) |
| Credential rotation fire-and-forget | fixed | `CredentialUpdate::update` returns a result; a failed store fails the refresh as `provider.transient` before the rotated token is adopted; `state::tests::the_update_sink_persists_rotated_credentials`, `state::tests::a_store_failure_is_surfaced`, `token_refresh_lifecycle::a_failed_credential_persist_fails_the_refresh` |

## Medium

- **Credential rotation persistence is fire-and-forget:** `unifs-provider-api/src/traits.rs:76` `CredentialUpdate::update` returns `()`; `auth.rs:193-200` mutates in-memory token before calling it; `state.rs:136-144,207-212` only warn on store failure. `ProviderFactory::restore_with_credential_update` (`:96-103`) silently drops the sink for any factory that doesn't override it. Spec (`specs/unifs-provider-api.md:345`) requires the core to re-save the blob.
- **Applied upload journal decode errors ignored:** `recovery.rs:311-322` drops `Err` and `continue`s, unlike the pending path at `:335-341`. Corrupt/incompatible applied journals make recovery report success without roll-forward.
- **Upload cleanup failures swallowed:** `files.rs:516-531` ignores both `delete_object` and `abort_upload` results in the `Absent` path; orphan objects/reservations can remain after the original error is returned.
- **Poisoned query locks become empty state:** `queries.rs:42-53,117-118` treat `Err` as "no vault" / "no flag reason".
- **Range reads discard the plan:** `download.rs:251` computes `plan_download_ranges` then throws it away; sees/hashes/opens all parts (also part of conflict B).
- **Per-read 8 MiB scratch allocation:** `upload.rs:106-111` allocates/zero-fills `read_size` on every source read; `EncodedFeed` lives across all parts.
- **`split_off` remainder copies:** `crypto/container.rs:398-405` and `:472-475` copy the remaining buffer per complete segment (quadratic within one push).
- **Test gaps:** no app-level rotated-credential persistence test; no app-level source/sink failure + temp-file cleanup test; no v1→v2 migration-with-data test (`db/unit_tests.rs:40-89` only fresh DBs); new `vault.decode_limit_bytes`/`object_limit_bytes` absent from `config_ranges.rs` and default fixtures; no end-to-end `Retry-After` header test.

## Low / informational

- `vault_flow.rs:29,973` hard-codes `MAX_ROTATION_CONVERGENCE = 8` rather than config.
- `error_map.rs:46-52` ignores HTTP-date form of `Retry-After`.
- `upload.rs:154-162` `drain()` reads and encodes the entire oversized source suffix before failing.
- `objects.rs:203-209` appends a chunk before checking `max_bytes` (overrun bounded to 8 MiB).
- Encrypted decoder checks final length only at `finish` (`transform.rs:183-210`) while plain decoder rejects in `push`; this is explicitly described in `specs/unifs-storage.md:337`, and the app writes to a temp file that is discarded on flag/error (`files.rs:654-670`), so no bad bytes reach the destination.
- Reviewer findings classified as **specified behavior, not defects:** best-effort backup mirroring (`specs/unifs-app.md:600`), forbidden stat/download→NotFound, and pre-existing file-I/O error mapping (unchanged in this branch).

## Clean areas

Protocol catalog/DTO/command/result additions are consistent across code, fixtures and specs; container nonce/AAD/counter/last-flag construction and header binding verification look sound; no added secret-bearing logs; streaming upload/download equivalence, commit-in-flight recovery, rotation/rebase and container boundary tests are strong.
