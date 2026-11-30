# AGENTS.md

## Project

Unifs is a Rust desktop app that unifies several cloud storage accounts into one encrypted virtual drive (private vault metadata, optional per-file encryption). It is a Cargo workspace of single-purpose crates; the UI is GPUI through gpui-kit; Google Drive is the only provider in v1.

## Current phase

The first full implementation exists but does not yet work end to end. The work now is manual and end-to-end testing of the real binary, fixing what that finds, and hardening toward a first working release. Slow and correct beats fast. There are no spec documents any more.

## Source of truth

In this order:

1. The user's instructions in the current session.
2. The tests. They define expected behavior; a behavior without a test is not guaranteed.
3. The code: types, error codes, the bus protocol, and `scripts/check-dependency-rules.sh`.
4. The original design, preserved at git tag `specs-final` (read with `git show specs-final:<path>`). It is history, not instructions. If code, tests and the old design disagree, report it; never silently restore old behavior.

## Stop and ask

Stop work on that part and report to the user before deciding when:

- expected behavior is unclear, or two sources disagree;
- a change would touch a contract: bus protocol messages, persisted formats (SQLite schema, vault CBOR, key envelope, encrypted file format), crypto parameters or constructions, error codes, golden files;
- a fix needs a new dependency, a new crate, or a change to the crate dependency rules;
- a test would have to be weakened, skipped or deleted.

The report names what you found (file and line), lists options with consequences, and gives a recommendation. Unrelated work may continue while waiting.

## TDD rules

Red → green → refactor. Every behavior starts with a failing test, and you verify it fails for the right reason. Write the minimum code to pass, then refactor with tests green. One behavior at a time; no production code without a failing test.

Every bug fix starts with a regression test that reproduces the bug and fails before the fix. Use the lowest test layer that reproduces it: unit, property, known-answer/golden, integration, crash injection, fuzzing, contract. Behavior-focused test names; typed fixtures. Never weaken, skip or delete a test to green a build.

## Work-unit workflow

A **work unit** is one bug fix or one small feature, reviewable in minutes. If it grows larger, split it and say so.

For each work unit, in order:

1. Announce it: what, why, which crates.
2. For a bug, reproduce it in a failing test. If it cannot be reproduced in a test, say so and stop.
3. Build with TDD.
4. Run the full gate (Commands below).
5. Present: root cause (for bugs), files changed, tests added, gate results. **Do not commit.**
6. Wait for user approval; rework and re-run the gate if needed.
7. After approval only: commit, one work unit per commit, Conventional Commits message describing the change.
8. Start the next work unit.

Never batch work units in one commit, never commit without approval, never start a new work unit before the previous one is committed.

## Manual and end-to-end testing

- The user runs the real binary. A problem they report is a bug: ask for the steps, the log output and a screenshot if missing, then reproduce it in a test before fixing.
- Run with logs: `RUST_LOG=info cargo run -p desktop` (stderr; default level `warn`).
- Config: `~/.config/unifs/config.toml` (template: `config.toml.example`). Data: `~/.local/share/unifs`.
- Real Google accounts are tested manually by the user only. Never use real credentials in automated tests or CI.
- When a bug reached the real binary because a mock or fake accepted something the real service rejects, also tighten the mock or contract tests so that class of bug is caught next time.

## Code rules

- Comments and rustdoc are allowed when they explain *why* or document a public API. No comments that restate the code; no references to deleted documents (spec names, section numbers).
- Crate dependency rules are enforced by `scripts/check-dependency-rules.sh`. `ui-gpui` depends only on `protocol` and `types` and talks to the core only through the bus; only `desktop` wires everything together.
- gpui-kit: use a kit component wherever one exists; compose missing ones from kit primitives in the UI's `components` module; never fork or patch kit code; style only through kit tokens; verify every API against the pinned version's source, never from memory.
- Time, randomness, network, filesystem, credential store, browser and file dialogs: injected ports only.
- Decision logic stays pure.
- No `unsafe`; no `unwrap` / `expect` / `panic` outside tests.
- Secrets are never logged and never on the global event broadcast; zeroize after use.
- Errors map to stable codes and kinds; every new error code gets a UI catalog message.
- No runtime-specific types in `protocol`.
- Tunable parameters come from configuration, not hard-coded values in logic.
- Persisted formats and golden files never change silently. A format change needs user approval first, a migration, and a test that migrates existing data.
- Coverage stays at or above 85% of lines.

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

The full gate is: format check, clippy, tests, deny, dependency rules. Run audit and coverage before any merge into `main`.

## Definition of done (work unit)

Test written first and now passing (for a bug, the regression test failed before the fix); full gate green; no unapproved contract, format or dependency change; user approved; committed.

## Rules about the user

- Do not add dependencies without asking. The workspace `Cargo.toml` is the approved list; keep exact pins where they exist (gpui-kit) and commit the lockfile.
- Never `git push`. Never merge into `main` without approval.
- Never commit secrets or a real `config.toml`.
- Never commit without user approval.
- Do not create new Markdown documentation (architecture, guides, specs) unless asked; that comes after the first working release.
- `KNOWN_ISSUES.md` lists only active issues and active limitations. Any known issue or limitation discovered in the code must be recorded there, one entry per issue, with current `file:line` locations verified against the source. When an issue is fixed or a limitation is implemented or otherwise resolved, delete its entry; never keep a resolved section or resolved history in that file.

## Tools

These rules apply in any agent environment. Use the commands, skills and subagents below when your environment provides them under these names; when it does not, follow the same practice manually. Nothing in this file depends on a specific tool.

### Working habits

- Use subagents for parallel exploration or independent review, so the main session keeps conclusions rather than file dumps.
- Keep a visible step list for multi-step work and tick items off as they finish.
- Plan before coding any change that spans several crates or touches a contract.

### Commands

| Command | What | When |
| --- | --- | --- |
| `rust-build` | Rust build diagnostics | Build or linker failures |
| `rust-test` | Rust test workflows | Adding or debugging tests |
| `rust-review` | Rust-focused review | After crate changes |
| `build-fix` | Fix failing builds | CI or local build red |
| `code-review` | General code review | Before presenting a work unit |
| `test-coverage` | Coverage guidance | Checking the 85% floor |
| `security-scan` | Security pass | Crypto, OAuth, credstore, logging changes |
| `quality-gate` | Pre-merge checklist | Before asking to merge into `main` |
| `plan` | Implementation planning | Non-trivial bug or multi-crate change |
| `orch-add-feature` | Feature orchestration | Coordinated multi-crate work |
| `orch-fix-defect` | Defect workflow | Bugs from manual testing, regressions, integrity issues |
| `review-security` | Security review flow | Before a release |

### Skills

| Skill | What | When |
| --- | --- | --- |
| `rust-testing` | Rust test patterns | Unit, property, integration setup |
| `rust-patterns` | Idiomatic Rust structure | New modules and APIs |
| `test-collaboration` | Test naming and structure | Writing or reorganizing tests |
| `module-regression` | Regression notes per module | After behavior changes |
| `hexagonal-architecture` | Ports and adapters | Engine crates vs `app` and `desktop` wiring |
| `security-reviewer` workflow via `review-security` | Secret handling, crypto boundaries | Crypto, protocol, credstore |
| `conventional-commit-review` | Commit message fit | After the user approves a commit |
| `documentation-lookup` | Up-to-date library docs | Checking a dependency's API |
| `git-workflow` | Branch and review hygiene | Non-trivial parallel work |
| `gpui-kit` | Setup, component catalog, GPUI mechanics, Coding Guides | Any UI change |
| `gpui-kit-design-guides` | Layout, spacing, hierarchy, states, overlays, copy | Any UI change |

### Subagents

| Subagent | What | When |
| --- | --- | --- |
| `rust-reviewer` | Rust correctness and lints | **Required** after Rust code changes |
| `rust-build-resolver` | Minimal compile fixes | Toolchain or workspace build breaks |
| `tdd-guide` | Tests-first enforcement | Every new behavior or bug fix |
| `planner` | Step-by-step plans | Multi-step fixes or features |
| `architect` | Crate boundaries and data flow | Protocol, vault, sync design questions |
| `code-reviewer` | Quality pass | After each work unit |
| `security-reviewer` | Threat-oriented review | Auth, crypto, logging, storage |
| `explore` / `code-explorer` | Codebase search | Tracing bus, journal or provider flows |
| `build-error-resolver` | Generic build fix | When the failure is not Rust-specific |
