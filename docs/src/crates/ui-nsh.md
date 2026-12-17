# ui-nsh

## Purpose

`ui-nsh` is the native desktop client. The package is named `ui-nsh`; the binary is `unifs-ui`. It talks to a running `unifsd` over IPC using `protocol` types, the same bus the CLI uses.

It holds no vault or provider logic. Screens submit `Command` and `Query` values, wait for replies on spawned tasks, and render session state, listings, accounts, settings and operations.

Targets are Linux and macOS: `main.rs` emits a `compile_error!` elsewhere, and only the Linux and macOS platform crates are declared. Theme tokens live in `crates/ui-nsh/src/ui/theme.json`; `nsh.json` names that file as `"theme"`. The `unifs-ui` binary installs those tokens on the Rust root at startup, and the `App` component registers with `tokens_from(theme::tokens)`, so `theme()` is the Unifs palette rather than nsh-base's default. Styled controls live in `crates/ui-nsh/src/ui/`.

```mermaid
flowchart LR
    T["theme.json"] --> B["unifs-ui binary<br/>installs tokens on the Rust root"]
    B --> A["App: tokens_from(theme::tokens)"]
    A --> P["theme() is the Unifs palette,<br/>not nsh-base default"]
    M["main.rs"] --> TGT["Linux and macOS only<br/>compile_error! elsewhere"]
```

## Position in the workspace

- Depends on `nsh-core` / `nsh-base` 0.9, the platform crates for Linux and macOS, [`ipc`](ipc.md), [`protocol`](protocol.md), [`types`](types.md), `uuid`, `thiserror`, `tracing`, `tracing-subscriber` and `tokio` (time).
- Integration tests depend on [`app`](app.md) to stand up an in-process daemon.
- Nothing depends on `ui-nsh`; it is a workspace binary.

```mermaid
flowchart LR
    NSH["nsh-core / nsh-base 0.9"] --> UI["ui-nsh"]
    PLAT["Linux and macOS platform crates"] --> UI
    IPC["ipc"] --> UI
    PROTOCOL["protocol"] --> UI
    TYPES["types"] --> UI
    EXT["uuid, thiserror, tracing, tokio time"] --> UI
    APP["app, integration tests"] --> UI
```

## How it works

```mermaid
flowchart TB
    THEME["theme.json"] --> TOKENS["compiled_tokens"] --> ROOT["Rust root tokens"]
    ROOT --> APP["App root (nsh-core)"]
    APP --> SCREENS["Screens: Files, Accounts,<br/>Settings, Operations"]
    SCREENS -->|"Command / Query"| CLIENT["DaemonClient"]
    CLIENT -->|IPC over Unix socket| DAEMON["unifsd"]
    DAEMON -->|"replies, GlobalEvent"| POLL["Spawned tasks and<br/>200 ms event poll"]
    POLL -->|"epoch bump"| SCREENS
```

1. On native targets it starts on the default Unix socket (`ipc::default_socket_path`). The endpoint is an `Endpoint::Unix` and can be replaced with `DaemonClient::set_endpoint` (for example in tests); the wasm build defaults to a TCP WebSocket at `127.0.0.1:8080`.
2. Connection, command and query work runs in `spawn` async tasks so the window thread is not blocked. Command events are awaited on the handle's event receiver; query replies go through `services/protocol_ui/ipc.rs`, which applies a 120-second timeout.
3. Session state is loaded with `Query::GetSessionState`. No vault shows create; a locked vault shows unlock; an unlocked vault shows Files, Accounts, Settings and Operations.
4. Global events are drained every 200 ms, up to 50 per tick. Vault, account and recovery changes bump the session epoch; operation progress bumps operations; finished file mutations, sync changes and flagged files bump the listing, so the visible page reloads.
5. Daemon `ErrorDto` values are mapped to user copy in `user_facing_error` (`services/protocol_ui/errors.rs`); unknown codes keep the error-kind hint and the code, plus any retry delay.

## Testing

- Inline unit tests cover error mapping, listing refresh rules, event summaries, formatting, operation labels and theme JSON parsing.
- `crates/ui-nsh/tests/daemon_ipc.rs` connects a `DaemonClient` to an in-process `ipc::Server` backed by `UnifsAppBuilder::in_memory`.
- Run: `cargo nextest run -p ui-nsh --all-targets`

```mermaid
flowchart LR
    T["cargo nextest run -p ui-nsh --all-targets"] --> U["inline unit tests<br/>error mapping, listing refresh rules,<br/>event summaries, formatting, theme JSON"]
    T --> I["tests/daemon_ipc.rs"]
    I --> C["DaemonClient"] --> S["in-process ipc::Server"] --> A["UnifsAppBuilder::in_memory"]
```

## Related pages

- [Architecture](../architecture.md)
- [Getting started](../getting-started.md)
- [UI and core message bus](../concepts/ui-bus.md)
- [ui-cli](ui-cli.md)
- [ipc](ipc.md)
