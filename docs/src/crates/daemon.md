# daemon

## Purpose

`daemon` is the composition root. The binary is `unifsd`. It loads configuration, builds `UnifsApp`, and serves `CoreHandle` over IPC.

## How it works

```mermaid
flowchart LR
    ARGS["CLI flags / env<br/>--socket, --data-dir, --ws-listen"] --> BOOT["bootstrap_daemon"]
    BOOT --> APP["UnifsApp<br/>runtime, engines, providers"]
    APP --> HANDLE["CoreHandle"]
    HANDLE --> UNIX["ipc::Server<br/>Unix socket"]
    HANDLE --> TCP["ipc::TcpServer<br/>only with --ws-listen"]
    UNIX --> CLIENTS["ui-cli / ui-nsh / tests"]
    TCP --> CLIENTS
    SIGNAL["SIGINT / SIGTERM"] -->|abort| UNIX
    SIGNAL -->|abort| TCP
```

1. Parse `--socket` / `UNIFS_SOCKET`, `--data-dir` / `UNIFS_DATA_DIR`, and optional `--ws-listen` / `UNIFS_WS_LISTEN`.
2. `bootstrap_daemon` opens the data directory and constructs `UnifsApp`.
3. `ipc::Server` listens on the Unix socket.
4. When `ws-listen` is set, `ipc::TcpServer` listens on that TCP address as well.
5. SIGINT or SIGTERM abort the servers.

Without Google Drive credentials the process still starts. Connecting an account then reports that Google Drive is not configured.

The `dev-local-provider` feature (debug builds) installs `provider-local` so tests and local development can run without Drive.

## Related pages

- [Getting started](../getting-started.md)
- [Runtime](../runtime.md)
- [app](app.md)
- [ipc](ipc.md)
