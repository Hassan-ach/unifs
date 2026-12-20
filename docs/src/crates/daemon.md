# daemon

## Purpose

`daemon` is the composition root. The binary is `unifsd`. It parses the process arguments, loads configuration through `app::bootstrap_daemon`, builds `UnifsApp`, recovers interrupted operations and serves `CoreHandle` over IPC.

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

1. Parse `--socket` / `UNIFS_SOCKET`, `--data-dir` / `UNIFS_DATA_DIR`, and optional `--ws-listen` / `UNIFS_WS_LISTEN`. The socket defaults to `ipc::default_socket_path` and the data directory to `app::data_dir`. A non-loopback `--ws-listen` address is refused unless `--ws-allow-remote` is passed.
2. `bootstrap_daemon` creates the data directory, loads `config.toml` (logging each warning), opens `unifs.sqlite` there, configures the `cache` directory, and constructs `UnifsApp`.
3. `recover_interrupted` runs once on a separate current-thread runtime and logs the `RecoveryReport` at info when it is not empty, or at warn when it records errors. A failure of the whole pass is logged and does not stop startup.
4. `ipc::Server::bind` listens on the Unix socket with a connection limit of 64.
5. When `ws-listen` is set, `ipc::TcpServer` listens on that TCP address as well, also with a limit of 64. The repeatable `--ws-allow-origin` flag fills the browser-origin allowlist; without it any handshake carrying an `Origin` header is rejected.
6. SIGINT or SIGTERM abort the servers, and the socket file is removed.

Logging is `tracing`, filtered to workspace crates only: external crates are suppressed at every level, including their warnings and errors, and `RUST_LOG` only configures workspace crate levels (`info` by default, a bare level such as `debug`, or directives such as `app=debug,storage=trace`). Records are written to two sinks: plain text without ANSI colors on stderr, and JSON lines to `data_dir/logs/unifsd.jsonl`. The filter lives in `crates/daemon/src/logging/filter.rs` and applies to both sinks. The file writer is non-blocking and drops lines when its bounded channel is full, the file rotates by size at 16 MiB keeping seven files, and `unifs-cli logs` reads them (see [operation journals](../concepts/operation-journals.md)).

Without Google Drive credentials the process still starts. Connecting an account then reports `app.config.gdrive_missing`.

The `dev-local-provider` Cargo feature (not tied to debug builds) makes `bootstrap_daemon` install a `provider-local` factory rooted at `<data-dir>/local-provider` and select the local database flavor, so tests and local development can run without Drive. `daemon` forwards the feature to `app`.

## Testing

`crates/daemon/src/tests.rs` covers logging initialization, bootstrap creating the app and the SQLite file, argument parsing, and `run` binding a server on a temporary socket. Run with `cargo nextest run -p daemon`.

## Related pages

- [Getting started](../getting-started.md)
- [Runtime](../runtime.md)
- [app](app.md)
- [ipc](ipc.md)
