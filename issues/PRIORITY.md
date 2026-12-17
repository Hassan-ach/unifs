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
| 1 | IPC-01 | HIGH | partial | E2 | Global state lock held across long work. Owner: split the lock; transfers, connect and sync now do their I/O outside it |
| 2 | PERF-01 | HIGH | open | E2 | 6-12 full remote listings per mutation |
| 3 | PERF-02 | HIGH | open | E2 | Journal re-encode + fsync per 8 MiB piece |
| 4 | PERF-03 / MEM-01 | HIGH | open | E2 | Full `VaultState` deep clone per applied record and per commit |
| 5 | MEM-02 | HIGH | open | E2 | Inline thumbnails inside `VaultState`, duplicated per clone |
| 6 | MEM-03 | HIGH | open | E2 | Compaction peak of 3-5 vault copies |
| 7 | MEM-04 | HIGH | open | E2 | Rebuild retains every change record since the snapshot |
| 8 | MEM-05 | HIGH | open | E2 | `vault_apply` journal never pruned; recovery loads all of it |
| 9 | DOC-01 | HIGH | open | E1 | Docs promise a dev/real data-directory isolation that does not exist |
| 10 | SEC-02 | HIGH | open (deprioritized) | E2 | Unauthenticated TCP WebSocket endpoint. Owner: unused until the browser client exists |
| 11 | DATA-03 | MEDIUM | open | E2 | `Absent` commit resolution can delete parts of a record that later wins |
| 12 | DATA-04 | MEDIUM | open | E2 | Thumbnail write failure desynchronizes DB and session, wedging the vault |

## Session log (branch `fix/audit-issues`)

Only the partial outcome is kept here; completed fixes are in the branch history.

| ID | Outcome | Verification |
|---|---|---|
| IPC-01 | partial | self-locking `Database` and `AppRng` pieces, one transactional lock for the vault/account group; commands lock per command; transfers, connect authorization, sync polls, rebuild downloads, backup/compaction maintenance do their I/O without the lock; vault lifecycle commands still hold it for their provider I/O; `cargo test -p db -p app -p daemon` |

With SEC-02 deprioritized by the owner (the browser client is not implemented yet), the next items by rank are IPC-01's remaining long commands (rebuild-from-cloud, backup/compaction after commit), then the PERF/MEM cluster.
