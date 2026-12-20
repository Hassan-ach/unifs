# Priority queue

Ordering rule, highest first:

1. **Severity** (`CRITICAL` > `HIGH` > `MEDIUM` > `LOW`).
2. **Evidence**: an issue with an executable proof outranks one of the same severity that is only reasoned (`E1` > `E2` > `E3`).
3. **Blast radius**: data loss, security exposure and silent corruption outrank slowdowns.
4. **Reachability**: issues on the default daemon/UI path outrank dev-only or latent paths.
5. **Fixability**: within a tier, a small verified fix outranks a large refactor.

Fixed findings are removed from this folder once verified; their entries and verification live in the git history of `fix/audit-issues`. Only open and partial findings are listed.

## Top of the queue

| Rank | ID | Severity | Status | Evidence | Why here |
|---|---|---|---|---|---|
| 1 | PERF-01 | HIGH | open | E2 | 6-12 full remote listings per mutation |
| 2 | PERF-02 | HIGH | open | E2 | Journal re-encode + fsync per 8 MiB piece |
| 3 | PERF-03 / MEM-01 | HIGH | open | E2 | Full `VaultState` deep clone per applied record and per commit |
| 4 | MEM-02 | HIGH | open | E2 | Inline thumbnails inside `VaultState`, duplicated per clone |
| 5 | MEM-03 | HIGH | open | E2 | Compaction peak of 3-5 vault copies |
| 6 | MEM-04 | HIGH | open | E2 | Rebuild retains every change record since the snapshot |
| 7 | SEC-02 | HIGH | partial (deprioritized) | E2 | TCP WebSocket has an Origin check and a loopback default, but no authentication. Owner: out of scope until the browser client exists |
| 8 | DATA-03 | MEDIUM | partial | E2 | `Absent` commit resolution no longer deletes parts; the failure is still reported for a record that may later win |

## Session log (branch `fix/audit-issues`)

Fixed entries keep their outcome summary here; the full entries live in the branch history.

| ID | Outcome | Verification |
|---|---|---|
| IPC-01 | fixed | self-locking `Database` and `AppRng`; one transactional lock for the vault/account group; commands lock per command. Provider I/O now runs outside the lock for transfers, connect authorization, sync polls, rebuild downloads, backup/compaction maintenance, password change, unlock discovery, recovery-unlock preparation, key rotation (prepare / run / finish with a generation guard) and master move plus secondary migration (copy, role switch and drain phases). Vault creation stays locked by owner decision; the `resume_rotation` recovery API stays locked because it has no daemon command path. | `cargo test -p app -p ui-cli -p daemon` (12 + 21 + 6 + 2 suites), `cargo clippy -p app -p ui-cli -p daemon --all-targets -- -D warnings`, `cargo fmt --all --check` |
| DATA-23 | fixed | the error path abandons the master-move journal and startup recovery marks interrupted master moves failed; `cargo test -p app --test core_bus`; daemon run: a `pending` journal was abandoned at startup and a retry no longer returned `app.operation.in_progress` |
| IPC-16 | fixed | `wait_for_query_result` returns `Result<QueryResult, QueryFailure>` and the CLI prints the daemon error; `cargo test -p ui-cli`; daemon run: `resolve-path nope` prints `query failed: code=app.node.not_found` instead of a timeout |
| DATA-25 | fixed | `upload_files` validates every path before uploading; `cargo test -p app --test core_bus an_upload_with_a_missing_path_uploads_nothing` |
| DATA-24 | fixed | startup recovery abandons pending recovery-set journals and the CLI can confirm or regenerate them; `cargo test -p app --test core_bus startup_recovery_clears_an_unfinished_recovery_set` and `cargo test -p ui-cli` |
| CQ-15 | fixed | the CLI now exposes unlock-with-recovery-key, regenerate/confirm/acknowledge-recovery-keys and rotate-vault-key, and prints recovery keys from create/rotate/regenerate/unlock; `cargo test -p ui-cli`; daemon run of the whole flow |
| IPC-09 | fixed: single-instance daemon lock; the live socket is never stolen and only the owned socket is removed | `cargo test -p ipc -p daemon --all-targets` |
| IPC-17 | fixed: interrupted recovery is a no-op while the vault is locked | `cargo test -p app --all-targets --features testkit/test-util` |
| IPC-18 | fixed: wire version validated on receipt | `cargo test -p ipc --all-targets` |
| IPC-20 | fixed: the CLI closes the WebSocket before exit | `cargo test -p ui-cli --all-targets` |
| CQ-09 | fixed: vfs user-input errors are `UserActionRequired` | `cargo test -p vfs --all-targets` |
| CQ-10 | fixed: recovery confirm is idempotent like acknowledge | `cargo test -p app --all-targets --features testkit/test-util` |
| CQ-11 | fixed: the gdrive hint points at the daemon config, not a nonexistent CLI feature | `cargo test -p ui-cli --all-targets` |
| CQ-13 | fixed: directory and missing upload paths are rejected with clear CLI messages | `cargo test -p app -p ui-cli --all-targets --features testkit/test-util` |
| CQ-14 | fixed: download refuses to overwrite without `--force` | `cargo test -p app -p ui-cli --all-targets --features testkit/test-util` |
| DATA-12 | fixed: the terminal event reflects the real outcome and delete receives the cancel flag | `cargo test -p app --all-targets --features testkit/test-util` |
| DATA-26 | fixed: storage statistics sum the stored part bytes | `cargo test -p app --all-targets --features testkit/test-util` |
| DATA-06, IPC-06, IPC-11, IPC-13, MEM-06, KNOWN-01, DOC-01, DOC-08, DOC-09, DOC-10, DOC-13, DOC-14, DOC-16, DOC-20 | fixed after re-verification; removed from the inventory | re-checked against the current tree; the removed entries are in this branch's history |
| DATA-03, SEC-02, SEC-03, MEM-12, DOC-04, DOC-12, DOC-15, DOC-17, DOC-18, DOC-24 | marked partial; the remaining part is named in each entry | same re-check |
| DATA-04, DATA-07, DATA-09, DATA-10, DATA-11, IPC-07, IPC-08 | fixed in the tier-A release-blocker stack (stack #50) | `cargo test --workspace --all-targets --features testkit/test-util`, `cargo clippy --workspace --all-targets --features testkit/test-util -- -D warnings`, `cargo fmt --all --check` |
| MEM-05 | fixed in the journal-retention-and-logging stack: applied journal rows of every kind are pruned to the newest 1000 after commands and after startup recovery, pending and failed rows are never pruned; an upload row is applied only when its work is finished or rolled back, and recovery resumes and finalizes a `VaultCommitted` upload; the daemon also writes a rotating JSON log, and the new `unifs-cli journal` and `unifs-cli logs` commands inspect the journal table and the log files | `cargo test -p db -p daemon --all-targets`, `cargo test -p ui-cli --all-targets`, `cargo test -p app --test core_bus restart_recovery`, `mdbook build docs` |

With IPC-01 fixed and SEC-02 deprioritized by the owner (the browser client is not implemented yet), the next items by rank are the PERF/MEM cluster (`PERF-01`, `PERF-02`, `PERF-03`, `MEM-02`).
