# Priority queue

Ordering rule, highest first:

1. **Severity** (`CRITICAL` > `HIGH` > `MEDIUM` > `LOW`).
2. **Evidence**: an issue with an executable proof outranks one of the same severity that is only reasoned (`E1` > `E2` > `E3`).
3. **Blast radius**: data loss, security exposure and silent corruption outrank slowdowns.
4. **Reachability**: issues on the default daemon/UI path outrank dev-only or latent paths.
5. **Fixability**: within a tier, a small verified fix outranks a large refactor.

## Top of the queue

| Rank | ID | Severity | Status | Evidence | Why here |
|---|---|---|---|---|---|
| 1 | SEC-01 | CRITICAL | fixed | E1 | Secrets replaced by `"[secret]"` on the IPC wire: daemon unlock/create/change-password are non-functional or seal vaults with a public placeholder |
| 2 | IPC-01 | HIGH | partial | E2 | Global state lock held across whole transfers and sync polls. Owner: split the lock; transfers and sync now do remote I/O outside it |
| 3 | DATA-01 | HIGH | fixed | E1 | Transient provider error silently drops download bytes and flags a healthy file as corrupt |
| 4 | DATA-02 | HIGH | fixed | E2 | No crash recovery at startup: a pending journal wedges account operations permanently |
| 5 | IPC-02 | HIGH | open | E2 | CLI uploads/downloads report failure after 30 s while the daemon keeps working |
| 6 | IPC-03 | HIGH | open | E2 | Desktop UI 120 s deadline + 10 ms poll on one serialized connection: long transfers starve every query |
| 7 | PERF-01 | HIGH | open | E2 | 6-12 full remote listings per mutation |
| 8 | PERF-02 | HIGH | open | E2 | Journal re-encode + fsync per 8 MiB piece |
| 9 | PERF-03 / MEM-01 | HIGH | open | E2 | Full `VaultState` deep clone per applied record and per commit |
| 10 | MEM-02 | HIGH | open | E2 | Inline thumbnails inside `VaultState`, duplicated per clone |
| 11 | MEM-03 | HIGH | open | E2 | Compaction peak of 3-5 vault copies |
| 12 | MEM-04 | HIGH | open | E2 | Rebuild retains every change record since the snapshot |
| 13 | MEM-05 | HIGH | open | E2 | `vault_apply` journal never pruned; recovery loads all of it |
| 14 | DOC-01 | HIGH | open | E1 | Docs promise a dev/real data-directory isolation that does not exist |
| 15 | SEC-02 | HIGH | open (deprioritized) | E2 | Unauthenticated TCP WebSocket endpoint. Owner: unused until the browser client exists |
| 16 | SEC-04 | MEDIUM | fixed | E2 | 64 MiB WebSocket buffers before the 1 MiB app check |
| 17 | DATA-05 | MEDIUM | fixed | E2 | Envelope GC can delete a newer envelope (lost password change) |
| 18 | IPC-04 | MEDIUM | fixed | E2 | Event poller dies on channel backpressure |
| 19 | DATA-03 | MEDIUM | open | E2 | `Absent` commit resolution can delete parts of a record that later wins |
| 20 | DATA-04 | MEDIUM | open | E2 | Thumbnail write failure desynchronizes DB and session, wedging the vault |

## Session log (branch `fix/audit-issues`)

| ID | Outcome | Verification |
|---|---|---|
| SEC-01 | fixed | `secret_value_survives_serialization_for_the_ipc_wire` (failed before: `left: "[secret]"`); `cargo test -p protocol` |
| DATA-01 | fixed | `a_source_error_keeps_the_prefix_readable_on_the_next_call`; `cargo test -p provider-gdrive` |
| DATA-02 | fixed | startup recovery wired in the daemon; cancelled master move now clears its journal; `cargo test -p daemon`, `account_migration` |
| DATA-05 | fixed | both deletion sites use `< keep`; existing app suite |
| DATA-16 | fixed | unparseable snapshot timestamp no longer looks ancient; `cargo test -p app --lib` |
| DATA-17 | fixed | quota falls back to `Unknown`; `cargo test -p provider-gdrive` |
| DATA-18 | fixed | `QuerySource::recovery_acknowledged` returns `Result<bool, _>`, both impls map the DB error, the call site propagates it; `cargo test -p app` |
| DATA-19 | fixed | credstore failure is logged; `cargo test -p app --lib` |
| IPC-04 | fixed | poller uses `send().await`, aborted with the connection; `cargo test -p ipc` |
| SEC-04 | fixed | shared `websocket_config()` on servers and clients; `cargo test -p ipc` |
| CQ-02 | fixed | `provider_timestamp_order_agrees_with_equality` (failed before); `cargo test -p types` |
| DOC-02 | fixed | README and getting-started say `info` |
| DOC-03 | fixed | `authorize_delay_ms` is now passed to the dev factory |
| DOC-07 / KNOWN-06 | fixed | `KNOWN_ISSUES.md` count corrected and stale #19 removed |
| IPC-01 | partial | grouped pieces: `AppState { shared (lock-free), db (own lock), rng (own lock), mutable (one transactional lock) }`; commands lock per command; upload/download run prepare → unlocked transfer → finish; sync poll already prepare/plan/apply; `cargo test -p db -p app -p daemon` |
| Lint gate | done | `indexing_slicing` promoted from `warn` to `deny`; workspace clippy is clean |

Everything else in the inventory is still `open`. With SEC-02 deprioritized by the owner (the browser client is not implemented yet), the next items by rank are IPC-01's remaining long commands (connect authorization, rebuild-from-cloud, backup/compaction after commit), IPC-02, IPC-03, then the PERF/MEM cluster.
