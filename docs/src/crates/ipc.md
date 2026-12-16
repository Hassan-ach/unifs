# ipc

## Purpose

`ipc` is the transport between clients and `unifsd`. Messages are `protocol` envelopes framed on a WebSocket. On Linux and macOS the default path is a Unix domain socket (`UNIFS_SOCKET`, else the runtime directory `unifs.sock`). The daemon can also listen on TCP (`UNIFS_WS_LISTEN`) for the same framing.

## Position in the workspace

- Depends on [`protocol`](protocol.md).
- Used by [`daemon`](daemon.md), [`ui-cli`](ui-cli.md) and [`ui-nsh`](ui-nsh.md).
- Integration tests use [`app`](app.md) to bind a server to a temporary socket.

## How it works

```mermaid
flowchart LR
    CLI["ui-cli"] -->|query / submit / try_next_event| SOCK
    NSH["ui-nsh"] -->|query / submit / try_next_event| SOCK
    WEB["BrowserClient (wasm)"] --> SOCK
    SOCK["Unix socket unifs.sock<br/>or TCP with UNIFS_WS_LISTEN"] --> SERVER["ipc::Server / TcpServer"]
    SERVER --> CORE["CoreHandle<br/>(app dispatch)"]
    CORE -->|QueryReply, RequestEvent, GlobalEvent| SERVER
    SERVER -->|WebSocket frames| SOCK
```

- `Server::bind` attaches a `CoreHandle` to a Unix socket and accepts clients.
- `Client::connect` opens that socket and returns a handle the UI uses for `query`, `submit` and `try_next_event`.
- `TcpServer` / `Client::connect_tcp` use the same protocol on a TCP address.
- A wasm `BrowserClient` exists for a browser host; the Linux and macOS binaries use the native Unix-socket client.

Clients poll command and query handles (`try_next_event`, `try_receive`) rather than blocking the caller. The CLI and the NSH client loop with a sleep until a terminal event, a reply, or a timeout.

## Related pages

- [Runtime](../runtime.md)
- [UI and core message bus](../concepts/ui-bus.md)
- [daemon](daemon.md)
