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
| 1 | IPC-01 | HIGH | partial | E2 | Global state lock held across whole transfers and sync polls. Owner: split the lock; transfers and sync now do remote I/O outside it |
| 2 | IPC-02 | HIGH | open | E2 | CLI uploads/downloads report failure after 30 s while the daemon keeps working |
| 3 | IPC-03 | HIGH | open | E2 | Desktop UI 120 s deadline + 10 ms poll on one serialized connection: long transfers starve every query |
| 4 | PERF-01 | HIGH | open | E2 | 6-12 full remote listings per mutation |
| 5 | PERF-02 | HIGH | open | E2 | Journal re-encode + fsync per 8 MiB piece |
| 6 | PERF-03 / MEM-01 | HIGH | open | E2 | Full `VaultState` deep clone per applied record and per commit |
| 7 | MEM-02 | HIGH | open | E2 | Inline thumbnails inside `VaultState`, duplicated per clone |
| 8 | MEM-03 | HIGH | open | E2 | Compaction peak of 3-5 vault copies |
| 9 | MEM-04 | HIGH | open | E2 | Rebuild retains every change record since the snapshot |
| 10 | MEM-05 | HIGH | open | E2 | `vault_apply` journal never pruned; recovery loads all of it |
| 11 | DOC-01 | HIGH | open | E1 | Docs promise a dev/real data-directory isolation that does not exist |
| 12 | SEC-02 | HIGH | open (deprioritized) | E2 | Unauthenticated TCP WebSocket endpoint. Owner: unused until the browser client exists |
| 13 | DATA-03 | MEDIUM | open | E2 | `Absent` commit resolution can delete parts of a record that later wins |
| 14 | DATA-04 | MEDIUM | open | E2 | Thumbnail write failure desynchronizes DB and session, wedging the vault |

## Session log (branch `fix/audit-issues`)

Only the partial outcome is kept here; completed fixes are in the branch history.

| ID | Outcome | Verification |
|---|---|---|
| IPC-01 | partial | grouped pieces: `AppState { shared (lock-free), db (own lock), rng (own lock), mutable (one transactional lock) }`; commands lock per command; upload/download run prepare → unlocked transfer → finish; sync poll already prepare/plan/apply; `cargo test -p db -p app -p daemon` |

With SEC-02 deprioritized by the owner (the browser client is not implemented yet), the next items by rank are IPC-01's remaining long commands (connect authorization, rebuild-from-cloud, backup/compaction after commit), IPC-02, IPC-03, then the PERF/MEM cluster.
