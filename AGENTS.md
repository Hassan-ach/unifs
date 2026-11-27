# AGENTS.md

## Project

Unifs is a Rust desktop app that unifies several cloud storage accounts into one encrypted virtual drive (private vault metadata, optional file encryption). Behavior is defined in [blueprint.md](blueprint.md) (v2.2); implementation is defined in [technical-spec.md](technical-spec.md) (v1.0).

## Autonomous delivery policy (`agent/dev` and its feature branches)

The operator has authorized autonomous work on `agent/dev` and the crate branches cut from it:

- Do not stop for a document conflict, ambiguity, missing value, or a request for approval. Choose the recommended, least-surprising option that stays closest to `blueprint.md` and `technical-spec.md`, record the choice in the crate spec and commit message, and continue.
- Commit each validated micro-feature without waiting for approval. Merge the feature branch back into `agent/dev` after its checks pass.
- Never push and never merge into `main`.
- Work in `order.md` order. Stop before `unifs-ui-gpui`; the UI and its dependent desktop composition root are out of scope for this run.
- Keep the existing hard bans: no comments or spec citations in code, no `unsafe`, no panicking helpers outside tests, no secrets, no weakened or deleted tests.
- Never add a dependency outside technical-spec §3.3 without checking whether an existing approved crate covers the need; if a new one is required, use the smallest maintained option and document it in the crate spec.

## Document hierarchy

| Document | Role |
| --- | --- |
| [blueprint.md](blueprint.md) | **What** the product does |
| [technical-spec.md](technical-spec.md) | **How** it is built (crates, formats, CI, tests) |
| `specs/<crate-name>.md` | **Per-crate** detail (you author each before work on that crate) |

Follow all three. Do not restate them in code, configuration, scripts, or fixtures; keep traceability in docs, review notes, and commit messages.

## Conflict rule

If documents conflict, or something is ambiguous, missing or wrong: **stop work on that part** and report to the user before deciding.

The report must name the documents and sections, quote the conflicting passages, list options with consequences, and give a recommendation. Never resolve silently and never edit blueprint, technical-spec, or crate specs. Unrelated work may continue while waiting.

## Missing crate spec

Before any code in `crates/<crate-name>/`, `specs/<crate-name>.md` must exist. If it does not, stop and tell the user. Do not write crate specs unless asked.

## TDD rules

Red → green → refactor. Every behavior starts with a failing test (wrong reason verified). Minimum code to pass, then refactor with tests green. One behavior at a time; no production code without a failing test.

Derive tests from specs; use behavior-focused test names and typed fixture rows instead of citations. Follow phase order and first-tests in technical-spec §17 and test layers in §14 (unit, property, known-answer/golden, integration, crash injection, fuzzing, contract). Never weaken, skip or delete a test to green a build.

## Micro-feature workflow

A **micro-feature** is one small behavior (or a few closely related ones) reviewable in minutes. If work grows larger, split it and say so.

For each micro-feature, in order:

1. Announce it (what + spec sections).
2. Build with TDD (above).
3. Run all checks: fmt, clippy, tests, dependency rules.
4. Present: files changed, tests added, spec sections, check results. **Do not commit.**
5. Wait for user approval; rework and re-run checks if needed.
6. After approval only: commit (message describes change + cites spec section).
7. Start the next micro-feature; repeat.

Never batch micro-features in one commit, never commit without approval, never start a new micro-feature before the previous one is committed.

## Spec rules (easy to break)

- No comments or Rust-specific documentation in code: no `//`, `/* */`, `///`, `//!`, or `#[doc]`. Code must be self-explanatory through names, types, constructors, pure functions, module boundaries, and tests.
- No spec citations in code, configuration, scripts, or fixtures. Exempt: shebangs and generated file headers. Markdown docs remain canonical.
- Crate dependency rules (technical-spec §3.2) and UI isolation via `unifs-protocol`.
- Time, randomness, network, filesystem, credential store and browser: injected abstractions only.
- Decision logic stays pure.
- No `unsafe`; no `unwrap` / `expect` / `panic` outside tests (workspace lints).
- Secrets never logged; zeroize after use.
- Errors map to stable kinds (technical-spec §4.3).
- No runtime-specific types in `unifs-protocol`.
- Parameters from configuration, not hard-coded defaults in logic.
- Binary formats and golden files never change silently.
- Spec documents contain no code.

## Commands

From the repository root (toolchain pinned by `rust-toolchain.toml`):

| Check | Command |
| --- | --- |
| Build | `cargo build --workspace` |
| Format | `cargo fmt --all` |
| Format (CI) | `cargo fmt --all -- --check` |
| Clippy | `cargo clippy --workspace --all-targets -- -D warnings` |
| Tests | `cargo nextest run --workspace --all-targets` |
| Deny | `cargo deny check` |
| Audit | `cargo audit` |
| Coverage | `cargo llvm-cov --workspace --all-targets` |
| Dependency rules | `bash scripts/check-dependency-rules.sh` |

Install `cargo-nextest`, `cargo-deny`, `cargo-audit`, and `cargo-llvm-cov` locally when running the full CI-equivalent suite.

## Definition of done (micro-feature)

Failing tests written first and now passing; all commands above pass; no comments, rustdoc, or spec citations added; no spec conflict; user approved; committed.

## Rules about the user

- Do not add dependencies outside technical-spec §3.3 without asking.
- Never `git push`.
- Never use real Google credentials in automation.
- Never commit secrets.
- Never commit without user approval.

## Tools

Curated for this Rust / TDD / SQLite / crypto / OAuth / GPUI / multi-OS CI repo. Everything else (marketing, mobile, Django, network homelab, visa, ML, etc.) was excluded as out of scope.

### Slash commands (`.cursor/commands`)

| Command | What | When |
| --- | --- | --- |
| `/rust-build` | Rust build diagnostics | Build or linker failures |
| `/rust-test` | Rust test workflows | Adding or debugging tests |
| `/rust-review` | Rust-focused review | After crate changes |
| `/build-fix` | Fix failing builds | CI or local build red |
| `/code-review` | General code review | Before presenting a micro-feature |
| `/test-coverage` | Coverage guidance | When coverage floor matters (§14) |
| `/security-scan` | Security pass | Crypto, OAuth, credstore, logging |
| `/quality-gate` | Pre-merge checklist | End of a micro-feature batch review |
| `/plan` | Implementation planning | New phase or non-trivial design |
| `/orch-add-feature` | Feature orchestration | Coordinated multi-crate work |
| `/orch-fix-defect` | Defect workflow | Regressions or flagged integrity bugs |
| `/review-security` | Security review flow | Before phase 9 / release hardening |

### Skills

| Skill | What | When |
| --- | --- | --- |
| `rust-testing` | Rust test patterns | Unit, property, integration setup |
| `rust-patterns` | Idiomatic Rust structure | New modules and APIs |
| `test-collaboration` | Test naming and structure | Aligning tests with specs |
| `module-regression` | Regression notes per module | After behavior changes |
| `hexagonal-architecture` | Ports and adapters | Engine crates vs `unifs-app` wiring |
| `security-reviewer` workflow via `review-security` | Secret handling, crypto boundaries | Crypto, protocol, credstore |
| `conventional-commit-review` | Commit message fit | After user approves a commit |
| `documentation-lookup` | Up-to-date library docs | Adding §3.3 dependencies |
| `git-workflow` | Branch and review hygiene | Non-trivial parallel work |

### Subagents

| Subagent | What | When |
| --- | --- | --- |
| `rust-reviewer` | Rust correctness and lints | **Required** after Rust code changes |
| `rust-build-resolver` | Minimal compile fixes | Toolchain or workspace build breaks |
| `tdd-guide` | Tests-first enforcement | New behavior in any crate |
| `planner` | Phased plans | Phase boundaries (technical-spec §17) |
| `architect` | Crate boundaries and data flow | Protocol, vault, sync design questions |
| `code-reviewer` | Quality pass | After each micro-feature |
| `security-reviewer` | Threat-oriented review | Auth, crypto, logging, storage |
| `explore` / `code-explorer` | Codebase search | Tracing bus, journal, or provider flows |
| `build-error-resolver` | Generic build fix | When failure is not Rust-specific |

### Cursor session tools

| Tool | What | When |
| --- | --- | --- |
| `Task` | Spawn subagents | Parallel review or exploration |
| `TodoWrite` | Step tracking | Multi-step scaffolding or phase work |
| `SwitchMode` | Plan vs Agent | Large design before coding |