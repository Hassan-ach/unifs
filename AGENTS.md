<!-- managed by bagent -->

# AGENTS.md

Entrypoint for coding agents. Read this file first, then load only the
files relevant to the current task from `.agents/`.

## Routing

| When the task is about | Read |
|---|---|
| code-review | `.agents/commands/code-review/code-review.md`, `.agents/agents/code-reviewer/code-reviewer.md`, `.agents/agents/commit-reviewer/commit-reviewer.md`, `.agents/skills/conventional-commit-review/SKILL.md`, `.agents/skills/issue-review/SKILL.md` |
| engineering | `.agents/skills/api-design/SKILL.md`, `.agents/agents/architect/architect.md`, `.agents/agents/build-error-resolver/build-error-resolver.md`, `.agents/skills/codebase-onboarding/SKILL.md`, `.agents/skills/coding-standards/SKILL.md`, `.agents/skills/error-handling/SKILL.md`, `.agents/skills/github-ops/SKILL.md`, `.agents/agents/performance-optimizer/performance-optimizer.md`, `.agents/commands/pr/pr.md`, `.agents/skills/pstack-architect/SKILL.md`, `.agents/skills/pstack-arena/SKILL.md`, `.agents/skills/pstack-automate-me/SKILL.md`, `.agents/skills/pstack-blast-radius/SKILL.md`, `.agents/skills/pstack-bro/SKILL.md`, `.agents/agents/pstack-comment-sicko/comment-sicko.md`, `.agents/skills/pstack-create-verification-skill/SKILL.md`, `.agents/skills/pstack-figure-it-out/SKILL.md`, `.agents/skills/pstack-how/SKILL.md`, `.agents/skills/pstack-interrogate/SKILL.md`, `.agents/rules/pstack-license/LICENSE`, `.agents/skills/pstack-maintain-verification-skill/SKILL.md`, `.agents/skills/pstack-make-bot-ui/SKILL.md`, `.agents/skills/pstack-no-comments/SKILL.md`, `.agents/agents/pstack-poteto-agent/poteto-agent.md`, `.agents/skills/pstack-poteto-mode/SKILL.md`, `.agents/skills/pstack-principle-attack-the-premise/SKILL.md`, `.agents/skills/pstack-principle-boundary-discipline/SKILL.md`, `.agents/skills/pstack-principle-build-the-lever/SKILL.md`, `.agents/skills/pstack-principle-encode-lessons-in-structure/SKILL.md`, `.agents/skills/pstack-principle-exhaust-the-design-space/SKILL.md`, `.agents/skills/pstack-principle-experience-first/SKILL.md`, `.agents/skills/pstack-principle-fix-root-causes/SKILL.md`, `.agents/skills/pstack-principle-foundational-thinking/SKILL.md`, `.agents/skills/pstack-principle-guard-the-context-window/SKILL.md`, `.agents/skills/pstack-principle-laziness-protocol/SKILL.md`, `.agents/skills/pstack-principle-make-operations-idempotent/SKILL.md`, `.agents/skills/pstack-principle-migrate-callers-then-delete-legacy-apis/SKILL.md`, `.agents/skills/pstack-principle-minimize-reader-load/SKILL.md`, `.agents/skills/pstack-principle-model-the-domain/SKILL.md`, `.agents/skills/pstack-principle-never-block-on-the-human/SKILL.md`, `.agents/skills/pstack-principle-outcome-oriented-execution/SKILL.md`, `.agents/skills/pstack-principle-prove-it-works/SKILL.md`, `.agents/skills/pstack-principle-redesign-from-first-principles/SKILL.md`, `.agents/skills/pstack-principle-separate-before-serializing-shared-state/SKILL.md`, `.agents/skills/pstack-principle-sequence-verifiable-units/SKILL.md`, `.agents/skills/pstack-principle-subtract-before-you-add/SKILL.md`, `.agents/skills/pstack-principle-test-behavior-not-implementation/SKILL.md`, `.agents/skills/pstack-principle-type-system-discipline/SKILL.md`, `.agents/skills/pstack-recall/SKILL.md`, `.agents/skills/pstack-reflect/SKILL.md`, `.agents/skills/pstack-setup-pstack/SKILL.md`, `.agents/skills/pstack-show-me-your-work/SKILL.md`, `.agents/skills/pstack-swarm/SKILL.md`, `.agents/skills/pstack-tdd/SKILL.md`, `.agents/skills/pstack-teach/SKILL.md`, `.agents/skills/pstack-technical-writing/SKILL.md`, `.agents/skills/pstack-typescript-best-practices/SKILL.md`, `.agents/skills/pstack-unslop/SKILL.md`, `.agents/skills/pstack-why/SKILL.md`, `.agents/skills/safety-guard/SKILL.md`, `.agents/agents/silent-failure-hunter/silent-failure-hunter.md`, `.agents/skills/verification-loop/SKILL.md` |
| general/debugging | `.agents/agents/debugging/debugging.md`, `.agents/skills/systematic-debugging/SKILL.md` |
| general/documentation | `.agents/agents/docs-lookup/docs-lookup.md`, `.agents/commands/update-docs/update-docs.md` |
| general/git | `.agents/commands/commit/commit.md`, `.agents/skills/git-workflow/SKILL.md` |
| languages/rust | `.agents/commands/rust-build/rust-build.md`, `.agents/agents/rust-build-resolver/rust-build-resolver.md`, `.agents/skills/rust-patterns/SKILL.md`, `.agents/commands/rust-review/rust-review.md`, `.agents/agents/rust-reviewer/rust-reviewer.md`, `.agents/commands/rust-test/rust-test.md`, `.agents/skills/rust-testing/SKILL.md` |
| planning | `.agents/commands/plan/plan.md`, `.agents/agents/planner/planner.md` |
| rules/common | `.agents/rules/common-code-review/code-review.md`, `.agents/rules/common-coding-style/coding-style.md`, `.agents/rules/common-development-workflow/development-workflow.md`, `.agents/rules/common-git-workflow/git-workflow.md`, `.agents/rules/common-performance/performance.md`, `.agents/rules/common-security/security.md`, `.agents/rules/common-testing/testing.md` |
| security | `.agents/skills/security-review/SKILL.md`, `.agents/agents/security-reviewer/security-reviewer.md` |
| testing | `.agents/agents/pr-test-analyzer/pr-test-analyzer.md`, `.agents/agents/tdd-guide/tdd-guide.md`, `.agents/skills/tdd-workflow/SKILL.md` |

## Rules (always apply)

- **common-code-review**: Imported rule from ecc (`.agents/rules/common-code-review/code-review.md`)
- **common-coding-style**: Imported rule from ecc (`.agents/rules/common-coding-style/coding-style.md`)
- **common-development-workflow**: Imported rule from ecc (`.agents/rules/common-development-workflow/development-workflow.md`)
- **common-git-workflow**: Imported rule from ecc (`.agents/rules/common-git-workflow/git-workflow.md`)
- **common-performance**: Imported rule from ecc (`.agents/rules/common-performance/performance.md`)
- **common-security**: Imported rule from ecc (`.agents/rules/common-security/security.md`)
- **common-testing**: Imported rule from ecc (`.agents/rules/common-testing/testing.md`)
- **pstack-license**: MIT license and copyright notice for the vendored pstack framework content (`.agents/rules/pstack-license/LICENSE`)
- **no-comments**: No comments whatsoever anywhere in the codebase — no inline comments, no block comments, no doc comments, no explanatory notes, no "on your right" remarks. Code must be self-documenting through naming and structure only. Single exception: a comment is allowed only when it is really important.

## Installed capabilities

### Skills

- **api-design** `engineering` → `.agents/skills/api-design/SKILL.md`
- **backend-patterns** `engineering` → `.agents/skills/backend-patterns/SKILL.md`
- **codebase-onboarding** `engineering` → `.agents/skills/codebase-onboarding/SKILL.md`
- **coding-standards** `engineering` → `.agents/skills/coding-standards/SKILL.md`
- **conventional-commit-review** `code-review` → `.agents/skills/conventional-commit-review/SKILL.md`
- **delivery-gate** `engineering` → `.agents/skills/delivery-gate/SKILL.md`
- **e2e-testing** `testing` → `.agents/skills/e2e-testing/SKILL.md`
- **error-handling** `engineering` → `.agents/skills/error-handling/SKILL.md`
- **frontend-patterns** `engineering` → `.agents/skills/frontend-patterns/SKILL.md`
- **github-ops** `engineering` → `.agents/skills/github-ops/SKILL.md`
- **git-workflow** `general/git` → `.agents/skills/git-workflow/SKILL.md`
- **hexagonal-architecture** `engineering` → `.agents/skills/hexagonal-architecture/SKILL.md`
- **issue-review** `code-review` → `.agents/skills/issue-review/SKILL.md`
- **module-regression** `testing` → `.agents/skills/module-regression/SKILL.md`
- **planning** `planning` → `.agents/skills/planning/SKILL.md`
- **rust-patterns** `languages/rust` → `.agents/skills/rust-patterns/SKILL.md`
- **rust-testing** `languages/rust` → `.agents/skills/rust-testing/SKILL.md`
- **safety-guard** `engineering` → `.agents/skills/safety-guard/SKILL.md`
- **security-review** `security` → `.agents/skills/security-review/SKILL.md`
- **specification** `planning` → `.agents/skills/specification/SKILL.md`
- **systematic-debugging** `general/debugging` → `.agents/skills/systematic-debugging/SKILL.md`
- **tdd-workflow** `testing` → `.agents/skills/tdd-workflow/SKILL.md`
- **test-driven-development** `testing` → `.agents/skills/test-driven-development/SKILL.md`
- **verification-loop** `engineering` → `.agents/skills/verification-loop/SKILL.md`
- **cli-developer** (pre-existing) → `.agents/skills/cli-developer/SKILL.md`

### Agents

- **architect** `engineering` → `.agents/agents/architect/architect.md`
- **build-error-resolver** `engineering` → `.agents/agents/build-error-resolver/build-error-resolver.md`
- **code-reviewer** `code-review` → `.agents/agents/code-reviewer/code-reviewer.md`
- **commit-reviewer** `code-review` → `.agents/agents/commit-reviewer/commit-reviewer.md`
- **debugging** `general/debugging` → `.agents/agents/debugging/debugging.md`
- **docs-lookup** `general/documentation` → `.agents/agents/docs-lookup/docs-lookup.md`
- **e2e-runner** `testing` → `.agents/agents/e2e-runner/e2e-runner.md`
- **performance-optimizer** `engineering` → `.agents/agents/performance-optimizer/performance-optimizer.md`
- **planner** `planning` → `.agents/agents/planner/planner.md`
- **pr-test-analyzer** `testing` → `.agents/agents/pr-test-analyzer/pr-test-analyzer.md`
- **rust-build-resolver** `languages/rust` → `.agents/agents/rust-build-resolver/rust-build-resolver.md`
- **rust-reviewer** `languages/rust` → `.agents/agents/rust-reviewer/rust-reviewer.md`
- **security-reviewer** `security` → `.agents/agents/security-reviewer/security-reviewer.md`
- **silent-failure-hunter** `engineering` → `.agents/agents/silent-failure-hunter/silent-failure-hunter.md`
- **tdd-guide** `testing` → `.agents/agents/tdd-guide/tdd-guide.md`
- **test-engineering** `testing` → `.agents/agents/test-engineering/test-engineering.md`

### Commands

- **code-review** `code-review` → `.agents/commands/code-review/code-review.md`
- **commit** `general/git` → `.agents/commands/commit/commit.md`
- **plan** `planning` → `.agents/commands/plan/plan.md`
- **pr** `engineering` → `.agents/commands/pr/pr.md`
- **quality-gate** `engineering` → `.agents/commands/quality-gate/quality-gate.md`
- **rust-build** `languages/rust` → `.agents/commands/rust-build/rust-build.md`
- **rust-review** `languages/rust` → `.agents/commands/rust-review/rust-review.md`
- **rust-test** `languages/rust` → `.agents/commands/rust-test/rust-test.md`
- **update-docs** `general/documentation` → `.agents/commands/update-docs/update-docs.md`

## Loading policy

- Load a file only when the task touches its topic; do not preload the whole catalog.
- Prefer the most specific file: a language resource before a general one.
- Language resources live under `.agents/skills/<id>/` and apply to files in that language.
- The `.agents/agents/`, `.agents/commands/`, `.agents/rules/`, `.agents/skills/`, `.agents/config.yaml` and `.agents/bagent.lock.json` files are the **bagent-managed local catalog** installed into this project's `.agents/` directory. Use these copies; do not rely on the global ECC catalog at `~/.config/opencode/`.
- `.agents/config.yaml` records the selection; `.agents/bagent.lock.json` pins exact versions.
- `.agents/` and `.opencode/` are git-ignored (see `.gitignore`).
