# Issues

Evidence-backed issue inventory for the Unifs workspace, organized by category.

Every entry was produced by read-only static review of the current source tree on 2026-12-17 (six parallel reviews over all 22 crates) and is cross-checked against `KNOWN_ISSUES.md`. No production code was changed to produce this inventory. `KNOWN_ISSUES.md` remains the canonical short list of known open issues; this folder is the full superset, including known issues and accepted-by-design limitations.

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
| `fixed` | Fixed on branch `fix/audit-issues`; the entry names the test or verification |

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

Counts are unique findings (a finding cross-referenced from two files is counted once).

| Severity | Count |
|---|---|
| CRITICAL | 1 |
| HIGH | 14 |
| MEDIUM | ~30 |
| LOW | ~40 |

The one CRITICAL is `SEC-01` (secrets replaced by `"[secret]"` on the IPC wire). Recommended order: `SEC-01` → `SEC-02` → `DATA-01`/`DATA-02` → lock scope (`IPC-01`) → memory/perf cluster (`PERF-01`, `PERF-02`, `PERF-03`, `MEM-02`) → documentation pass (`DOC-*`).
