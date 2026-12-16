# ui-nsh

## Purpose

`ui-nsh` is the native desktop client. The package is named `ui-nsh`; the binary is `unifs-ui`. It talks to a running `unifsd` over IPC using `protocol` types, the same bus the CLI uses.

It holds no vault or provider logic. Screens submit `Command` and `Query` values, wait for replies on spawned tasks, and render session state, listings, accounts, settings and operations.

Targets are Linux and macOS. Theme tokens live in `crates/ui-nsh/src/ui/theme.json`. `nsh.json` names that file as `"theme"`. The `unifs-ui` binary also installs those tokens on the Rust root at startup so `theme()` is the Unifs palette, not nsh-base’s default. Styled controls live in `crates/ui-nsh/src/ui/`.

## Position in the workspace

- Depends on `nsh-core` / `nsh-base`, platform crates for Linux and macOS, [`ipc`](ipc.md), [`protocol`](protocol.md) and [`types`](types.md).
- Integration tests depend on [`app`](app.md) to stand up an in-process daemon.
- Nothing depends on `ui-nsh`; it is a workspace binary.

## How it works

```mermaid
flowchart TB
    THEME["theme.json"] --> TOKENS["compiled_tokens"] --> ROOT["Rust root tokens"]
    ROOT --> APP["App root (nsh-core)"]
    APP --> SCREENS["Screens: Files, Accounts,<br/>Settings, Operations"]
    SCREENS -->|"Command / Query"| CLIENT["DaemonClient"]
    CLIENT -->|IPC over Unix socket| DAEMON["unifsd"]
    DAEMON -->|"replies, GlobalEvent"| POLL["Spawned poll tasks<br/>with timeout"]
    POLL -->|"epoch bump"| SCREENS
```

1. On start it connects to the default Unix socket (`ipc::default_socket_path`, overridable for tests).
2. Connection, command and query work runs in `spawn` async tasks so the window thread is not blocked. Completions are polled with a timeout (`crates/ui-nsh/src/services/protocol_ui.rs`).
3. Session state is loaded with `Query::GetSessionState`. No vault shows create; a locked vault shows unlock; an unlocked vault shows Files, Accounts, Settings and Operations.
4. Global events are drained on an interval. File mutations that finish, sync changes and flagged files bump listing or session epochs so the visible page reloads.
5. Daemon `ErrorDto` values are mapped to user copy in `user_facing_error`; unknown codes keep the error-kind hint and the code.

## Testing

- Unit tests cover error mapping, listing refresh rules, formatting and theme JSON parse.
- `crates/ui-nsh/tests/daemon_ipc.rs` connects a `DaemonClient` to an in-process `Server`.
- Run: `cargo nextest run -p ui-nsh --all-targets`

## Related pages

- [Architecture](../architecture.md)
- [Getting started](../getting-started.md)
- [UI and core message bus](../concepts/ui-bus.md)
- [ui-cli](ui-cli.md)
- [ipc](ipc.md)
