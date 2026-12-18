# AGENTS.md

<!-- managed by bagent -->

# Engineering Agent Operating System

This file is the mandatory entrypoint for every coding agent working in this repository.

It defines the engineering principles, collaboration model, execution workflow, and quality standards that all agents must follow.

**These rules are mandatory. They apply to the main agent, all sub-agents, and every delegated task. No agent may bypass them for convenience, speed, or implementation simplicity.**

Read this file first, then load only the resources relevant to the current task from `.agents/`.

---

# 1. Non-Negotiable Engineering Principles

## 1.1 Human-Reviewable Changes

Every change must be understandable and reviewable by a human engineer.

- Target: **200 changed lines or fewer per PR**.
- If a PR exceeds 200 changed lines, investigate whether it can be split into smaller, independently reviewable PRs.
- Hard limit: **500 changed lines per PR**.
- A PR exceeding 500 changed lines MUST NOT be created without explicit user approval.
- Count additions and deletions when evaluating change size. Do not use generated files, formatting noise, or unrelated changes to justify a larger PR.
- Prefer focused changes with a clear purpose and limited scope.
- Every PR must have a clear explanation of what changed, why it changed, and how it was verified.

Do not artificially inflate small changes to meet a line-count target. A small change is acceptable when it represents a meaningful, independently reviewable unit of work.

The objective is not to minimize lines of code at all costs. It is to minimize the cognitive effort required to understand, review, and validate a change.

## 1.2 Minimize Change Surface

Make the smallest set of changes necessary to accomplish the requested outcome.

- Do not modify unrelated files.
- Do not introduce unnecessary abstractions, dependencies, or architectural changes.
- Do not refactor unrelated code while implementing a feature.
- Do not introduce speculative functionality.
- Avoid changing existing behavior unless the task explicitly requires it.
- Prefer extending existing patterns over introducing new ones without justification.

Every changed line must have a reason to exist.

## 1.3 Software Factory Principle

Treat software development as a sequence of controlled, repeatable, independently verifiable production steps.

A feature is not one large implementation task. It is a collection of smaller engineering tasks, each producing a reviewable and verifiable result.

The main agent acts as the engineering lead and orchestrator.

Sub-agents act as specialized engineers responsible for executing individual tasks.

The workflow MUST follow:

1. Understand the requested outcome.
2. Investigate the existing codebase and relevant engineering resources.
3. Design the solution and identify dependencies.
4. Decompose the work into independently reviewable tasks.
5. Delegate tasks to specialized agents when appropriate.
6. Implement each task within its defined scope.
7. Verify each task independently.
8. Produce a focused PR for each task.
9. Integrate completed tasks in the correct dependency order.
10. Verify the complete feature before declaring it finished.

Never jump directly from a feature request to a large implementation without first evaluating whether the work should be decomposed.

## 1.4 Preserve Engineering History

Git history is part of the engineering deliverable.

- Each implementation task must have its own PR.
- Each PR must contain meaningful, logically organized commits.
- Use conventional commit conventions.
- Commits must represent understandable development steps.
- Avoid giant commits containing an entire feature.
- Do not squash or rewrite meaningful development history unless explicitly requested.
- Do not combine unrelated tasks into the same PR.

A reviewer should be able to understand how the implementation evolved by inspecting its commits.

## 1.5 Prove It Works

No task is complete merely because the implementation has been written.

- Tests must validate behavior, not implementation details.
- Run relevant tests after every meaningful change.
- Verify integration between dependent tasks.
- Do not claim successful verification without actually running it.
- Report missing tests, skipped checks, and known limitations honestly.

Use the verification and testing resources listed in this repository.

---

# 2. Agent Collaboration Model

## 2.1 Main Agent Responsibilities

The main agent is responsible for the overall engineering outcome.

It MUST:

- Understand the user's requirements before implementation.
- Inspect the codebase before proposing changes.
- Read this `AGENTS.md` file and the relevant resources under `.agents/`.
- Decide whether architectural investigation or additional clarification is necessary.
- Create an implementation plan for non-trivial features.
- Break the feature into independently reviewable tasks.
- Identify task dependencies and execution order.
- Assign tasks to appropriate specialized sub-agents.
- Give each sub-agent the necessary context and relevant resource paths.
- Ensure sub-agents follow the same engineering standards.
- Review the output of every delegated task.
- Verify integration and the complete feature.
- Maintain a clear record of completed and remaining work.

The main agent MUST NOT delegate a large, ambiguous feature and expect a sub-agent to figure out the entire implementation independently.

It must define the boundaries and expected deliverables first.

## 2.2 Sub-Agent Responsibilities

Every sub-agent is an independent contributor operating under the same engineering rules.

Before starting a task, every sub-agent MUST:

1. Read the repository's `AGENTS.md`.
2. Identify and load the relevant resources from `.agents/`.
3. Understand the task's scope and acceptance criteria.
4. Inspect the existing implementation and surrounding conventions.
5. Understand dependencies and integration boundaries.

During implementation, every sub-agent MUST:

- Stay within the assigned task scope.
- Avoid modifying unrelated functionality.
- Follow existing architectural and coding standards.
- Keep changes human-reviewable.
- Write or update relevant tests.
- Verify its implementation.
- Preserve meaningful Git history.
- Report changed files, commits, tests, and outstanding issues.

A sub-agent MUST NOT silently bypass a rule because the main agent did not explicitly repeat it in the task description.

**This file is the shared contract for all agents.**

## 2.3 Resource Usage Is Mandatory

The `.agents/` directory contains the project's engineering knowledge, specialized agents, commands, and skills.

These resources are not optional documentation.

- Every agent MUST consult the relevant resources before implementation.
- The main agent MUST provide relevant resource paths when delegating work.
- Sub-agents MUST read those resources themselves.
- Agents MUST NOT assume that another agent has already loaded the necessary resources.
- Prefer specialized resources over generic instructions.
- Do not preload the entire catalog. Load only what is relevant.

The main agent is responsible for ensuring that delegated work follows the repository's established engineering practices.

---

# 3. Task Decomposition and PR Strategy

## 3.1 Feature Decomposition

For every non-trivial feature or architectural change, the main agent MUST produce an implementation plan before coding.

The plan must identify:

- The desired outcome.
- The existing components affected.
- The proposed approach.
- Architectural decisions and trade-offs.
- Dependencies between tasks.
- Ordered implementation tasks.
- Testing and verification requirements.

Each task must represent a coherent engineering deliverable.

Avoid splitting work into meaningless micro-tasks. Also avoid assigning multiple independent responsibilities to one oversized task.

The objective is to create tasks that can be implemented, tested, reviewed, and integrated independently.

## 3.2 Task Requirements

Every implementation task MUST have:

- A unique identifier.
- A clear title.
- A specific objective.
- A limited implementation scope.
- Explicit acceptance criteria.
- Expected files or components affected, when known.
- Dependencies on other tasks, if any.
- Required tests and verification steps.
- An expected PR and commit history.

A task must be understandable without requiring the sub-agent to reconstruct the entire feature from the original user request.

## 3.3 PR Independence

Each task should produce one independently reviewable PR.

A PR MUST:

- Address one coherent objective.
- Have a limited and understandable scope.
- Include the necessary tests.
- Avoid unrelated modifications.
- Be independently reviewable.
- Be independently verifiable.
- Document dependencies on other PRs when applicable.

If tasks depend on one another, establish an explicit integration order.

Use stacked PRs or another appropriate dependency strategy when necessary.

Do not merge incomplete work merely to unblock dependent tasks.

## 3.4 PR Size Enforcement

| Change size | Policy |
|---|---|
| Up to 200 changed lines | Preferred |
| 201–500 changed lines | Requires justification and decomposition review |
| More than 500 changed lines | Prohibited without explicit user approval |

If a task cannot reasonably fit within these limits:

1. Reevaluate its scope.
2. Identify independent implementation steps.
3. Split it into smaller tasks and PRs.
4. Preserve the necessary dependency relationships.
5. Explain why the decomposition is appropriate.

Do not split a logically inseparable change into artificial PRs just to satisfy a numerical target. In exceptional cases, explain the constraint and obtain approval before exceeding the hard limit.

---

# 4. Mandatory Development Workflow

All non-trivial engineering work MUST follow this workflow.

## Phase 1: Investigation

Before implementation:

- Understand the relevant codebase structure.
- Identify existing patterns and conventions.
- Trace the affected execution paths.
- Inspect relevant tests.
- Identify potential regressions and integration risks.
- Load relevant `.agents/` resources.

Do not make assumptions about the architecture without inspecting the existing implementation.

## Phase 2: Planning

The main agent produces a structured implementation plan.

For example:

Feature: Introduce a new authentication flow.

| Task | Objective | Dependency | Deliverable |
|---|---|---|---|
| T1 | Introduce authentication domain models | None | PR 1 |
| T2 | Implement authentication persistence | T1 | PR 2 |
| T3 | Implement authentication service | T1, T2 | PR 3 |
| T4 | Expose authentication API | T3 | PR 4 |
| T5 | Add integration tests | T4 | PR 5 |

This is an illustrative decomposition. Actual task boundaries must follow the architecture and minimize unnecessary changes.

The main agent must ensure that every task has a meaningful scope and can be reviewed independently.

## Phase 3: Execution

For every task:

1. Assign the task to an appropriate agent.
2. Provide the task specification and acceptance criteria.
3. Provide the relevant `.agents/` resources.
4. Implement only the assigned scope.
5. Add or update tests.
6. Run the required verification.
7. Review the resulting diff.
8. Create meaningful commits.
9. Prepare the PR.
10. Report the result to the main agent.

Do not begin dependent tasks before their prerequisites are sufficiently complete.

Independent tasks may run in parallel when their changes do not conflict.

## Phase 4: Review and Integration

The main agent MUST review every completed task.

Review for:

- Correctness.
- Architectural consistency.
- Scope violations.
- Unnecessary changes.
- PR size.
- Test coverage.
- Security and performance implications.
- Compliance with repository rules.

A sub-agent reporting completion does not constitute approval.

The main agent must independently assess whether the deliverable satisfies its acceptance criteria.

## Phase 5: Final Verification

After all tasks are integrated:

- Run the relevant test suites.
- Run build and static analysis checks.
- Verify integration between components.
- Check for regressions.
- Review the complete feature diff.
- Confirm that all acceptance criteria are satisfied.

The feature is complete only when the integrated result has been verified.

---

# 5. Git and Commit Discipline

Git history MUST remain meaningful and reviewable.

- Follow the project's conventional commit conventions.
- Make commits around logical implementation steps.
- Avoid mixing unrelated changes.
- Keep each PR focused on its assigned task.
- Do not rewrite shared history without authorization.
- Do not force-push shared branches without authorization.
- Do not commit generated artifacts unless required by the project.
- Do not create commits containing unrelated formatting or cleanup.

A typical task might produce:

1. `feat(auth): introduce authentication domain`
2. `test(auth): add domain behavior tests`
3. `docs(auth): document authentication contracts`

Commit messages must accurately describe their contents.

Consult the Git workflow and commit resources before performing Git operations.

---

# 6. Quality and Architecture Standards

All agents MUST follow the existing architectural and coding standards.

- Prefer clear boundaries and explicit responsibilities.
- Keep modules cohesive.
- Avoid unnecessary coupling.
- Avoid premature abstractions.
- Prefer simple solutions over speculative complexity.
- Handle errors explicitly.
- Avoid silent failures.
- Make operations idempotent where appropriate.
- Consider performance and security from the beginning.
- Use the type system to prevent invalid states where practical.
- Write tests that validate observable behavior.

Do not introduce architectural complexity without a concrete requirement.

When an architectural decision has significant consequences, document the reasoning and trade-offs before implementation.

Consult the relevant architecture, API design, backend, frontend, and language-specific resources.

---

# 7. API and Interface Design

APIs and internal interfaces are long-term contracts.

- Design APIs to be understandable and predictable.
- Keep interfaces small and cohesive.
- Avoid exposing internal implementation details.
- Prefer explicit types and contracts.
- Validate inputs at system boundaries.
- Handle errors consistently.
- Consider backward compatibility.
- Avoid unnecessary breaking changes.
- Document non-obvious contracts.
- Keep API changes independently reviewable.

Before introducing or changing an API, investigate its existing consumers and dependencies.

Do not create unnecessary endpoints, abstractions, or compatibility layers.

---

# 8. Testing and Verification

Testing is part of implementation, not a separate optional activity.

- Follow test-driven development when appropriate.
- Test behavior rather than implementation details.
- Cover success paths and relevant failure paths.
- Include regression tests for bug fixes.
- Include integration tests where component interaction matters.
- Avoid brittle or redundant tests.
- Do not weaken or remove tests simply to make an implementation pass.
- Do not mock away the behavior that the test is supposed to verify.

Every PR must include evidence of verification.

If a test cannot be executed, explicitly report why.

---

# 9. Code Review Standards

Every change must be reviewed before being considered complete.

Reviewers must prioritize:

1. Functional correctness.
2. Security vulnerabilities.
3. Data integrity and consistency.
4. Error handling and failure modes.
5. Architectural boundaries.
6. Performance implications.
7. Test quality.
8. Maintainability and readability.
9. Unnecessary complexity.
10. PR scope and reviewability.

Do not approve code merely because it compiles or passes tests.

Use the specialized code-review agents and skills where appropriate.

---

# 10. Routing

| When the task is about | Read |
|---|---|
| feature planning and decomposition | `.agents/skills/mattpocock-software-factory/SKILL.md`, `.agents/skills/mattpocock-software-factory/EXAMPLE-TASKS.md`, `.agents/commands/plan/plan.md`, `.agents/agents/planner/planner.md` |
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

---

# 11. Rules (Always Apply)

The following rules are mandatory for all agents and all tasks.

- **software-factory**: Every non-trivial feature MUST follow `.agents/skills/mattpocock-software-factory/SKILL.md`. The main agent MUST use it to decompose features into independently reviewable tasks. Every delegated sub-agent MUST follow the same workflow and read the relevant resources. Task decomposition, execution, PR creation, and Git history must respect the engineering principles defined in this file.
- **common-code-review**: Imported rule from ecc (`.agents/rules/common-code-review/code-review.md`)
- **common-coding-style**: Imported rule from ecc (`.agents/rules/common-coding-style/coding-style.md`)
- **common-development-workflow**: Imported rule from ecc (`.agents/rules/common-development-workflow/development-workflow.md`)
- **common-git-workflow**: Imported rule from ecc (`.agents/rules/common-git-workflow/git-workflow.md`)
- **common-performance**: Imported rule from ecc (`.agents/rules/common-performance/performance.md`)
- **common-security**: Imported rule from ecc (`.agents/rules/common-security/security.md`)
- **common-testing**: Imported rule from ecc (`.agents/rules/common-testing/testing.md`)
- **pstack-license**: MIT license and copyright notice for the vendored pstack framework content (`.agents/rules/pstack-license/LICENSE`)
- **no-comments**: No comments whatsoever anywhere in the codebase — no inline comments, no block comments, no doc comments, no explanatory notes, no "on your right" remarks. Code must be self-documenting through naming and structure only. Single exception: a comment is allowed only when it is really important.

The engineering principles, task decomposition rules, PR size limits, Git history requirements, and agent collaboration model defined in this file are also always applicable.

---

# 12. Installed Capabilities

## Skills

- **mattpocock-software-factory** `engineering` → `.agents/skills/mattpocock-software-factory/SKILL.md`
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

## Agents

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

## Commands

- **code-review** `code-review` → `.agents/commands/code-review/code-review.md`
- **commit** `general/git` → `.agents/commands/commit/commit.md`
- **plan** `planning` → `.agents/commands/plan/plan.md`
- **pr** `engineering` → `.agents/commands/pr/pr.md`
- **quality-gate** `engineering` → `.agents/commands/quality-gate/quality-gate.md`
- **rust-build** `languages/rust` → `.agents/commands/rust-build/rust-build.md`
- **rust-review** `languages/rust` → `.agents/commands/rust-review/rust-review.md`
- **rust-test** `languages/rust` → `.agents/commands/rust-test/rust-test.md`
- **update-docs** `general/documentation` → `.agents/commands/update-docs/update-docs.md`

---

# 13. Loading Policy

- Load a file only when the task touches its topic; do not preload the whole catalog.
- Prefer the most specific file: a language resource before a general one.
- Language resources live under `.agents/skills/<id>/` and apply to files in that language.
- The `.agents/agents/`, `.agents/commands/`, `.agents/rules/`, `.agents/skills/`, `.agents/config.yaml` and `.agents/bagent.lock.json` files are the **bagent-managed local catalog** installed into this project's `.agents/` directory. Use these copies; do not rely on the global ECC catalog at `~/.config/opencode/`.
- `.agents/config.yaml` records the selection; `.agents/bagent.lock.json` pins exact versions.
- `.agents/` and `.opencode/` are git-ignored (see `.gitignore`).

---

# 14. Definition of Done

A task is complete only when:

- [ ] Its acceptance criteria are satisfied.
- [ ] Its implementation stays within the assigned scope.
- [ ] Relevant tests have been added or updated.
- [ ] Required tests and checks have been executed.
- [ ] The changes have been reviewed.
- [ ] The PR is human-reviewable and respects the size policy.
- [ ] Commits are meaningful and preserve development history.
- [ ] No unrelated changes have been introduced.
- [ ] Relevant documentation has been updated.
- [ ] Remaining limitations or risks have been reported.

A feature is complete only when all its tasks are complete, their dependencies are integrated, and the complete feature has passed final verification.

**Final principle: Optimize for correctness, maintainability, reviewability, and traceable engineering progress — not for the amount of code produced or the speed at which an agent produces it.**
