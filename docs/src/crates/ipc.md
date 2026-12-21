# ipc

## Purpose

`ipc` is the transport between clients and `unifsd`. Messages are `protocol` `WireEnvelope` values serialized as JSON text frames on a WebSocket. The native server listens on a Unix domain socket by default; the daemon can also expose a TCP listener for browser and remote clients. A wasm client exists for browser hosts.

```mermaid
flowchart LR
    C["clients: ui-cli, ui-nsh, wasm"] -->|"WireEnvelope as JSON text frames"| T["ipc transport"]
    T -->|"commands, queries"| D["unifsd CoreHandle"]
    D -->|"QueryReply, RequestEvent, GlobalEvent"| C
    T --- U["Unix socket, native default"]
    T --- P["TCP listener, browser and remote"]
```

## Position in the workspace

- Depends on [`protocol`](protocol.md) and [`types`](types.md). On non-wasm targets it also depends on [`app`](app.md), `tokio` and `tokio-tungstenite`; on wasm it depends on `web-sys`, `wasm-bindgen`, `js-sys` and `getrandom`.
- Used by [`daemon`](daemon.md), [`ui-cli`](ui-cli.md) and [`ui-nsh`](ui-nsh.md).
- Integration tests use [`app`](app.md) to bind a server to a temporary socket.

## How it works

```mermaid
flowchart LR
    CLI["ui-cli"] -->|"query / submit / try_next_event"| SOCK
    NSH["ui-nsh"] -->|"query / submit / try_next_event"| SOCK
    SOCK["Unix socket unifs.sock"] --> SERVER["ipc::Server"]
    WEB["BrowserClient (wasm)"] -->|WebSocket| TCP["ipc::TcpServer"]
    TCP --> CORE2["CoreHandle"]
    SERVER --> CORE["CoreHandle<br/>(app dispatch)"]
    CORE -->|"QueryReply, RequestEvent, GlobalEvent"| SERVER
    SERVER -->|WebSocket frames| SOCK
    CORE2 -->|WebSocket frames| TCP
```

- `Server::bind(handle, socket_path, max_connections)` attaches a `CoreHandle` to a Unix socket and accepts clients. The default path is `ipc::default_socket_path()`: `$XDG_RUNTIME_DIR/unifs.sock`, `~/Library/Application Support/Unifs/unifs.sock` on macOS, or the system temp directory when neither exists. `UNIFS_SOCKET` is read by the daemon and CLI, not by `ipc`.
- `bind_listener` creates the parent directory, removes a stale socket file and sets the socket mode to `0600`.
- `Client::connect(path)` opens that socket; `Client::connect_tcp(addr)` reaches a TCP listener. Both return a `Client`; `handle()` or `into_handle()` yields the `CoreHandle` the UI drives.
- `TcpServer::bind(handle, addr, max_connections, allowed_origins)` serves the same protocol on TCP. Each server counts its live connections and rejects new ones past the limit. During the WebSocket handshake a request without an `Origin` header is accepted; a request with one is accepted only when it exactly matches an allowlist entry, and is otherwise rejected with HTTP 403.
- `BrowserClient::connect(url)` is the wasm counterpart, bridging the browser's `WebSocket` to the same `CoreHandle`.

Clients poll command and query handles (`try_next_event`, `try_receive`) rather than blocking the caller. The CLI polls with a short sleep until a terminal event, a reply, or a timeout for ordinary commands, and waits without a timeout for long-running file and node commands. The NSH client awaits command events and applies a 120-second timeout to query replies.

Both client bridges keep pending maps keyed by request id for commands and by correlation id for queries, and forward `GlobalEvent` values into an overflow-enabled broadcast.

## Main types

| Name | Role |
| --- | --- |
| `Server`, `TcpServer` | Native WebSocket listeners over Unix socket or TCP. |
| `Client`, `open_websocket` | Native client; `Client::connect`, `Client::connect_tcp`. |
| `BrowserClient` | wasm WebSocket client. |
| `default_socket_path`, `bind_listener` | Socket path resolution and listener setup. |
| `IpcdError` | Transport, WebSocket, protocol and I/O errors. |
| `framing::{serialize, deserialize_ui_to_core, deserialize_core_to_ui}` | JSON envelope framing. |

```mermaid
classDiagram
    class Server {
      +bind(handle, socket_path, max_connections)
    }
    class TcpServer {
      +bind(handle, addr, max_connections)
    }
    class Client {
      +connect(path)
      +connect_tcp(addr)
      +handle()
      +into_handle()
    }
    class BrowserClient {
      +connect(url)
    }
    class IpcdError {
      transport
      protocol
      io
    }
    class framing {
      +serialize()
      +deserialize_ui_to_core()
      +deserialize_core_to_ui()
    }
    Server --> framing
    TcpServer --> framing
    Client --> framing
    BrowserClient --> framing
    Server --> IpcdError
    Client --> IpcdError
```

## Testing

Inline tests cover framing, the connection loop and the socket helpers. Integration tests live in `crates/ipc/tests/`: `client_connect.rs`, `client_handle.rs` and `daemon.rs` (ping/pong, session-state and account queries, the legacy auth envelope and WebSocket close against a real `Server`). Run with `cargo nextest run -p ipc`.

```mermaid
flowchart TD
    N["cargo nextest run -p ipc"] --> U["inline tests<br/>framing, connection loop, socket helpers"]
    N --> I["crates/ipc/tests/"]
    I --> C1["client_connect.rs"]
    I --> C2["client_handle.rs"]
    I --> C3["daemon.rs<br/>ping/pong, session and account queries,<br/>legacy auth envelope, WebSocket close"]
    C3 --> S["real ipc::Server"]
```

## Related pages

- [Runtime](../runtime.md)
- [UI and core message bus](../concepts/ui-bus.md)
- [daemon](daemon.md)
