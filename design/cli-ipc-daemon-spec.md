# CLI IPC Daemon Spec

## Goal
Make `unifs-cli` talk to the running `unifsd` daemon over IPC (WebSocket + TLS) instead of building and running `UnifsApp` in-process.

## Constraints
- Follow TDD (write failing test first, confirm red, then implement green).
- Follow AGENTS.md rules: no comments in code, small/focused changes, Rust style rules, error handling, no `unwrap/expect` in production code.
- Keep existing command behavior and output stable where practical.
- Reuse `protocol` wire types and existing `ipc` framing/TLS/server code.
- CLI stays synchronous; IPC client may use an internal tokio runtime on a background thread.
- After each task: run relevant tests, report result and `git diff --stat`, then commit.

## Tasks

### Task 1 - IPC client connect/auth
Add an IPC client in `crates/ipc` that connects to the daemon over `wss://` using `ipc::tls::client_config()`, performs `UiToCore::Auth` when a token is provided, and waits for `CoreToUi::Pong`.
- Add failing tests first in `crates/ipc` (integration/unit) that start a real `ipc::Server` on `127.0.0.1:0` and assert successful connect+auth, and auth failure on bad token.
- Implement minimal client API (e.g. `Client::connect(addr, token)`) and export from `ipc::lib`.
- Verify: `cargo test -p ipc`.

### Task 2 - IPC client CoreHandle bridge for query/submit
Extend the IPC client so callers get a `protocol::CoreHandle` backed by the daemon connection.
- Add failing tests first: query `GetSessionState` through bridged `CoreHandle` returns `SessionState::NoVault`; submit a command (e.g. `SetEncryptionDefault` or a command valid for NoVault state) returns terminal request events over the bridged handle.
- Implement by bridging protocol command/query channels to WS messages and routing `CoreToUi::QueryReply` / `CoreToUi::RequestEvent` back to the per-request channels created by `CoreHandle`.
- Keep the bridge internal to `ipc` client module; no changes to protocol channel semantics.
- Verify: `cargo test -p ipc`.

### Task 3 - CLI daemon connection options
Add CLI options/env for daemon connection:
- `--daemon-addr <ADDR>` (default `127.0.0.1:8765`)
- `--daemon-token <TOKEN>` (optional; also read `UNIFS_DAEMON_TOKEN` env if flag missing)
- Keep existing `--config` and `--data-dir` flags for now but they are not used for in-process app build once IPC mode is active.
- Add failing tests for arg parsing/defaulting.
- Verify: `cargo test -p ui-cli --lib` (or relevant target).

### Task 4 - Switch CLI to daemon-backed CoreHandle
Change `ui-cli` to connect to daemon via `ipc` client and use returned `CoreHandle` instead of building `UnifsApp` in-process.
- Add/adjust failing tests first where practical.
- Update `crates/ui-cli/Cargo.toml` dependencies (`ipc`, tokio if needed by client API; avoid direct app build in main path).
- Update `commands/mod.rs` / `main.rs` so subcommands run against daemon handle.
- Map connection/auth failures to clear CLI errors.
- Verify: `cargo test -p ui-cli --lib` and `cargo test -p ui-cli --tests` as applicable.

### Task 5 - Adapt CLI command tests to daemon-backed execution
Update CLI integration-style command tests to run against a real in-process daemon server (test app + ipc::Server + ipc client) instead of calling `build_core_local` directly.
- Preserve test coverage/intent.
- Keep tests deterministic and isolated (temp dirs / localhost:0).
- Verify: `cargo test -p ui-cli`.

### Task 6 - Cleanup and docs
Remove dead in-process CLI wiring that is no longer used, update README/CLI help text to mention daemon address/token, and ensure workspace checks pass for touched crates.
- Verify: `cargo fmt --all -- --check` (or fmt), `cargo clippy -p ipc -p ui-cli -p daemon -- -D warnings` (scoped), and relevant tests.

## Done Criteria
- `unifs-cli` subcommands operate by connecting to `unifsd` over IPC.
- No in-process `UnifsApp` build in CLI runtime path.
- IPC client has automated tests.
- CLI tests pass.
- Changes committed per task.
