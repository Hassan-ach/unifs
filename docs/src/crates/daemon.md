# daemon

## Purpose

`daemon` is the composition root. The binary is `unifsd`. It parses the process arguments, loads configuration through `app::bootstrap_daemon`, builds `UnifsApp`, recovers interrupted operations and serves `CoreHandle` over IPC.

```mermaid
flowchart TD
    DAEMON["daemon / unifsd"] --> OWN["owns: process entry, arguments,<br/>logging, signals"]
    DAEMON --> DELEG["delegates"]
    DELEG --> APP["app::bootstrap_daemon<br/>config, database, UnifsApp"]
    DELEG --> IPC["ipc::Server and ipc::TcpServer<br/>transport"]
```

## How it works

```mermaid
flowchart LR
    ARGS["CLI flags / env<br/>--socket, --data-dir, --ws-listen"] --> BOOT["bootstrap_daemon"]
    BOOT --> APP["UnifsApp<br/>runtime, engines, providers"]
    APP --> REC["recover_interrupted<br/>one startup pass"]
    REC --> HANDLE["CoreHandle"]
    HANDLE --> UNIX["ipc::Server<br/>Unix socket"]
    HANDLE --> TCP["ipc::TcpServer<br/>only with --ws-listen"]
    UNIX --> CLIENTS["ui-cli / ui-nsh / tests"]
    TCP --> CLIENTS
    SIGNAL["SIGINT / SIGTERM"] -->|abort| UNIX
    SIGNAL -->|abort| TCP
```

1. Parse `--socket` / `UNIFS_SOCKET`, `--data-dir` / `UNIFS_DATA_DIR`, and optional `--ws-listen` / `UNIFS_WS_LISTEN`. The socket defaults to `ipc::default_socket_path` and the data directory to `app::data_dir`.
2. `bootstrap_daemon` creates the data directory, loads `config.toml` (logging each warning), opens `unifs.sqlite` there, configures the `cache` directory, and constructs `UnifsApp`.
3. `recover_interrupted` runs once on a separate current-thread runtime and logs the `RecoveryReport` when it is not empty. A failure is logged and does not stop startup.
4. `ipc::Server::bind` listens on the Unix socket with a connection limit of 64.
5. When `ws-listen` is set, `ipc::TcpServer` listens on that TCP address as well, also with a limit of 64.
6. SIGINT or SIGTERM abort the servers, and the socket file is removed.

Logging is `tracing` with `RUST_LOG` (`info` by default) written to stderr without ANSI colors.

Without Google Drive credentials the process still starts. Connecting an account then reports `app.config.gdrive_missing`.

The `dev-local-provider` Cargo feature (not tied to debug builds) makes `bootstrap_daemon` install a `provider-local` factory rooted at `<data-dir>/local-provider` and select the local database flavor, so tests and local development can run without Drive. `daemon` forwards the feature to `app`.

## Testing

`crates/daemon/src/tests.rs` covers logging initialization, bootstrap creating the app and the SQLite file, argument parsing, and `run` binding a server on a temporary socket. Run with `cargo nextest run -p daemon`.

```mermaid
flowchart LR
    T["crates/daemon/src/tests.rs"] --> L["logging initialization"]
    T --> B["bootstrap: app and SQLite file"]
    T --> A["argument parsing"]
    T --> R["run binds a server<br/>on a temporary socket"]
```

## Related pages

- [Getting started](../getting-started.md)
- [Runtime](../runtime.md)
- [app](app.md)
- [ipc](ipc.md)
