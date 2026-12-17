# Issues

Evidence-backed issue inventory for the Unifs workspace, organized by category.

Every entry was produced by read-only static review of the current source tree on 2026-12-17 (six parallel reviews over all 22 crates) and is cross-checked against `KNOWN_ISSUES.md`. `KNOWN_ISSUES.md` remains the canonical short list of known open issues; this folder is the full superset, including known issues and accepted-by-design limitations. Fixed findings are removed from this folder once verified; their entries and verification live in the git history of `fix/audit-issues`. What remains here is open and partial work, plus the known and accepted-by-design lists.

## Files

| File | Prefix | Scope |
|---|---|---|
| [security.md](security.md) | `SEC` | Secrets on the wire, authentication, permissions, sensitive buffers |
| [data-integrity.md](data-integrity.md) | `DATA` | Corruption, loss, wrong outcomes, silent failures |
| [concurrency-and-ipc.md](concurrency-and-ipc.md) | `IPC` | Locks, async runtime, protocol, transport, database concurrency |
| [performance.md](performance.md) | `PERF` | Hot spots, algorithmic cost, per-request work |
| [memory.md](memory.md) | `MEM` | Retention, leaks, unbounded growth, peak usage |
| [documentation.md](documentation.md) | `DOC` | Docs that disagree with the code, or are missing |
| [code-quality.md](code-quality.md) | `CQ` | Contracts, lint gaps, dead code, maintainability |
| [known-issues.md](known-issues.md) | `KNOWN` | Mirror of the `KNOWN_ISSUES.md` entries with evidence |
| [accepted-by-design.md](accepted-by-design.md) | `DESIGN`, `BOOK` | Accepted limitations and book-documented limitations |
| [PRIORITY.md](PRIORITY.md) | - | Ordering rule, the ranked queue and the session log of fixes |

## Status

| Status | Meaning |
|---|---|
| `open` | New finding from this review; not in `KNOWN_ISSUES.md` |
| `known` | Already tracked in `KNOWN_ISSUES.md` |
| `stale` | Tracked, but no longer reproduces in the current tree |
| `accepted` | Deliberate behavior or limitation, not a defect |
| `partial` | Partially fixed or mitigated; the remaining part is named in the entry |

## Evidence levels

| Level | Meaning |
|---|---|
| `E1` | Executable or mechanical proof: a command or test in the entry demonstrates it today |
| `E2` | Code proof: exact `file:line` references with the behavior traced through the code |
| `E3` | Reasoned: derived from code reading without a confirming test; needs verification before fixing |

Most entries are `E2`. `E3` entries are not confirmed by running code yet. No benchmarks exist in the repository, so `PERF` and `MEM` severities are estimates of impact from code analysis, not measurements.

## Conventions

- `file:line` locations refer to the tree at the time of the review and drift as modules split.
- Severity: `CRITICAL` (security or data loss now), `HIGH`, `MEDIUM`, `LOW`.
- **Verify** suggests the test that would prove the issue; when no test exists it says what to write.
- Cross-references (`Cross-ref: MEM-01`) link duplicated findings across categories; the issue is written in full only once, in its primary file.

## Summary

Counts are unique remaining findings in the seven category files (a finding cross-referenced from two files is counted once). Known issues and accepted-by-design entries are listed separately and not counted.

| Severity | Open | Partial |
|---|---|---|
| CRITICAL | 0 | 0 |
| HIGH | 10 | 1 |
| MEDIUM | 37 | 0 |
| LOW | 52 | 0 |

No CRITICAL finding remains and no partial is left: `IPC-01` (lock scope) was completed and removed. Recommended order: the memory/perf cluster (`PERF-01`, `PERF-02`, `PERF-03`, `MEM-02`), then the documentation pass (`DOC-*`). `SEC-02` is deprioritized by the owner until the browser client ships. The entries added after the 2026-12-17 end-to-end daemon run (`DATA-26`, `IPC-17..20`, `CQ-09..14`) are marked `E1` when the daemon reproduction is described. `DATA-23`, `DATA-24`, `DATA-25`, `IPC-16` and `CQ-15` were fixed in the same session; the outcomes are in `PRIORITY.md`.
