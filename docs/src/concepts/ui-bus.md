# UI and core message bus

## What it is

The bus is the only connection between clients and the core. It carries commands from `ui-cli` and `ui-nsh` to `app` (through IPC in production), queries in the same direction with one reply each, and global events in the opposite direction. Every message type and both channel endpoints live in `protocol`.

```mermaid
flowchart LR
    CLI[ui-cli] --> IPC[IPC bus]
    NSH[ui-nsh] --> IPC
    IPC --> CORE[app core]
    CORE --> IPC
    IPC --> CLI
    IPC --> NSH
```

## Why the project uses it

- Clients talk to the daemon over IPC using `protocol` types. The bus is the only vocabulary the two sides share, so a client cannot reach into engine state even by accident.
- Engine work must not run on the UI thread. A command hands work to the core and returns immediately with a handle; the UI keeps rendering while the core works.
- Failures become data. A failed command arrives as `ErrorDto` on its own stream, so the UI can show a message and stay alive. See [Error model](error-model.md).
- Work survives a retry. The UI chooses a request id before submitting, and the core treats a repeated id as a replay instead of repeating the side effect.
- Tests use the same endpoints as production. App tests and `ui-nsh` IPC tests stand up a real `CoreHandle` (in-process or over a Unix socket).

```mermaid
flowchart LR
    UI["UI thread"] --> SUBMIT["submit command, get handle"]
    SUBMIT --> RENDER["keep rendering"]
    CORE["core worker"] --> EVENT["events on the handle"]
    EVENT --> UI
```

## How it works in Unifs

### The five channels

| Family | Direction | Channel | Default capacity | Payload |
| --- | --- | --- | --- | --- |
| Command | UI → core | `async_channel::bounded` | 64 in `new`, 128 in `daemon()` | `CommandRequest` (envelope plus `RequestEventSender`) |
| Request events | core → UI | `async_channel::unbounded` | per request | `RequestEvent` |
| Query | UI → core | `async_channel::bounded` | 64 in `new`, 128 in `daemon()` | `QueryEnvelope` (query plus `QueryReplySender`) |
| Query reply | core → UI | `async_channel::bounded(1)` | per query | `QueryReply` |
| Global event | core → every UI receiver | `async_broadcast` | 256 in `new`, 512 in `daemon()` | `GlobalEvent` |

`UnifsAppBuilder::new` sets the smaller defaults; `daemon()` raises them to 128, 128 and 512, and `bootstrap_daemon` uses `daemon()`. Zero is rejected with `app.config.bus`. `with_bus_capacity` overrides them. `CoreHandle` holds the command and query senders and the event receiver; `app` keeps the opposite ends.

```mermaid
flowchart LR
    UI["UI client"] -->|"CommandRequest, bounded"| CORE["core"]
    CORE -->|"RequestEvent, per request"| UI
    UI -->|"QueryEnvelope, bounded"| CORE
    CORE -->|"QueryReply, one slot"| UI
    CORE -->|"GlobalEvent, broadcast"| UI
```

### Submitting a command

1. A client builds `CommandEnvelope::new(request_id, command)` with a fresh UUID v4 and calls `CoreHandle::submit` (over IPC in production).
2. `submit` takes the envelope, so a caller that must keep an id builds the envelope with it directly; the shipped clients always submit a fresh id. The app test harness wraps this in its own `submit_with_id` helper.
3. `CoreHandle::submit` creates an unbounded event channel for this request, wraps it with the envelope in a `CommandRequest`, and `try_send`s that on the command channel.
4. A full command channel returns `ProtocolError::CommandBusFull`. A closed channel returns `CommandBusClosed`.
5. `dispatch::serve` calls `prepare`, which registers the request id in the operation registry.
6. A first submission goes to the command worker, except `CancelOperation`, which is handled on the ingest loop so it can cancel a command that is already running.
7. The worker sends `Accepted`, checks the cancellation flag, marks the operation running, executes under the `CoreState` lock, and ends with `Completed` or `Failed`.

Clients poll the returned handle until a terminal event, a timeout, or a disconnect. `ui-nsh` awaits it inside spawned tasks in its screens, so the window stays responsive; the poll helper is `await_terminal_command` in `crates/ui-nsh/src/services/protocol_ui/ipc.rs`.

```mermaid
sequenceDiagram
    participant UI
    participant H as CoreHandle
    participant D as dispatch
    participant W as worker
    UI->>H: submit CommandEnvelope with a fresh UUID
    H->>D: try_send CommandRequest
    D->>D: prepare: register the request id
    alt first submission
        D->>W: queue unless CancelOperation
        W-->>UI: Accepted
        W-->>UI: Completed or Failed
    else replay
        D-->>UI: Accepted
        D-->>UI: recorded terminal, or wait for it
    end
```

### The per-command event stream

`RequestEvent` has four variants:

| Variant | Meaning |
| --- | --- |
| `Accepted` | The core took the request. Always first. |
| `Progress(Progress)` | Optional progress, coalesced (see below). |
| `Completed(CommandResult)` | Success with a typed payload. |
| `Failed(ErrorDto)` | Failure with a code, kind and safe context. |

`RequestEvent::is_terminal` is true only for `Completed` and `Failed`. Every answered command gets exactly one terminal event. The per-request channel is unbounded, so progress cannot block the worker.

Dropping a `CommandHandle` closes the stream. `RequestEventSender::send` then returns `RequestStreamClosed`; `app` discards that error with `let _ = events.send(...)`. The operation keeps running and only the result is lost to that receiver.

```mermaid
stateDiagram-v2
    [*] --> Accepted
    Accepted --> Progress
    Progress --> Progress
    Accepted --> Completed
    Accepted --> Failed
    Progress --> Completed
    Progress --> Failed
    Completed --> [*]
    Failed --> [*]
```

### Queries

There are twelve queries, from `ListFolder` to `ListOperationsDetailed`. `CoreHandle::query` creates a one-reply channel, sends a `QueryEnvelope`, and returns a `QueryHandle`.

`QueryReplySender::reply` and `QueryReplySender::fail` take `self`, so a second reply cannot be written. `QueryHandle::try_receive` returns `Ok(None)` while the sender is alive with no reply, `Ok(Some(reply))` once, and `QueryStreamClosed` after that. Clients poll until a reply, a timeout, or a closed stream.

`app` answers each query in a `spawn_blocking` task. When the app has a persistent database, a `QueryContext` holds a handle to the database and answers without locking `CoreState`; otherwise the query locks `CoreState`. Queries therefore do not queue behind a long command when the context exists, though both still contend for the database's own connection lock.

```mermaid
sequenceDiagram
    participant UI
    participant H as CoreHandle
    participant D as dispatch
    participant Q as QueryContext or CoreState
    UI->>H: query
    H->>D: try_send QueryEnvelope with a one-slot reply
    D->>Q: spawn_blocking execute
    Q-->>D: QueryResult or AppError
    D-->>UI: QueryReply::Ok or QueryReply::Failed
```

### Global events

`GlobalEvent` broadcasts state changes that are not tied to one request:

- `SyncStateChanged`, `AccountStatusChanged`, `FileFlagged`, `RecoveryStatusChanged`
- `VaultLocked`, `VaultUnlocked`
- `OperationProgress`

`app` enables overflow on the broadcast channel and emits with `try_broadcast`, ignoring the result. A slow receiver loses events instead of stalling the core.

`ui-nsh` polls `try_next_event` on a 200 ms interval (`AppState::poll_events` in `crates/ui-nsh/src/state/events.rs`, at most 50 events per tick). Vault, account, recovery, progress and listing-related events bump epochs held in `crates/ui-nsh/src/state/app_state.rs`, so the visible page reloads. A poll error while connected is shown as a disconnect. Overflow is a protocol error on that poll (`EventStreamOverflowed`); the client does not reconstruct missed events one by one.

```mermaid
flowchart LR
    PROD["code that produces state changes"] -->|"try_broadcast"| BC["async_broadcast with overflow"]
    BC --> R1["ui-nsh receiver"]
    BC --> R2["other receiver"]
    R1 -.->|"slow"| LOST["events lost, core does not stall"]
```

### Idempotency and replay

`CommandEnvelope::idempotency_key` is the request id. `classify_submission` compares identifiers only: the same id is `Replay`, a different id is `FirstSubmission`, whatever the command body says.

`OperationRegistry::register` holds one entry per request id: kind, state, progress, cancel flag, terminal event, a `watch` sender, a sequence number and an optional label. Its behavior:

| Situation | Result |
| --- | --- |
| Id already in memory, terminal recorded | `Accepted`, then that terminal event again |
| Id already in memory, still running | `Accepted`, then wait on the `watch` channel for the original terminal |
| Id absent, mutating command, database says the id completed | `Accepted`, then `Failed(app.operation.finished)` |
| Id absent, non-mutating command | Treated as a first submission |
| Registry or database lookup fails | `Accepted`, then `Failed` with the lookup error |

`is_mutation` is everything except `UnlockVault`, `UnlockWithRecoveryKey`, `DownloadFile` and `CancelOperation`. When a persistent database is open, a mutating command records completion in it, so the refusal survives a restart. Non-mutating commands are remembered only in memory, so after a restart the same id executes again.

```mermaid
flowchart TD
    A["command with request id"] --> B{"id in memory?"}
    B -- "terminal recorded" --> C["Accepted, then the terminal event again"]
    B -- "still running" --> D["Accepted, then wait on the watch channel"]
    B -- no --> E{"mutating and database says completed?"}
    E -- yes --> F["Accepted, then Failed app.operation.finished"]
    E -- no --> G["first submission"]
```

When the registry holds more than 512 entries, it removes the oldest finished entry it can find. If every entry is still active, it stops instead of evicting running work, so the count can briefly exceed 512.

### Progress

`BusProgress` exists for uploads and downloads. It receives `storage::ProgressEvent` values, updates the registry first, then asks a `ProgressCoalescer`. The coalescer is built from `bus.progress_max_rate` (default 10 in `AppConfig`), so `min_interval_ms` is `1000 / rate`. The first observation always passes; later ones pass only when the elapsed clock time reaches the interval. A backward clock reading is suppressed.

An accepted observation is written twice: as `RequestEvent::Progress` on the command stream and as `GlobalEvent::OperationProgress` on the broadcast. Transfer, verify, delete and relocate phases report `Bytes`; planning, reservation, commit, done and flagged phases report `Steps`.

The diagram shows the path of one accepted observation to both streams.

```mermaid
sequenceDiagram
    participant UI
    participant Core as app::dispatch
    participant Reg as OperationRegistry
    participant Worker
    UI->>Core: CommandRequest(CommandEnvelope, event sender)
    Core->>Reg: register(request_id, kind)
    alt first submission
        Core->>Worker: queue
        Worker-->>UI: Accepted
        Worker-->>UI: Progress (zero or more)
        Worker-->>UI: Completed or Failed
    else replay
        Core-->>UI: Accepted
        Core-->>UI: recorded terminal, or wait then terminal
    end
```

### Core execution

`dispatch::serve` spawns one command worker thread. It drains a worker queue whose capacity equals the command channel capacity and runs commands one at a time. Queries are dispatched to blocking tasks, and global events are broadcast directly by the code that produces them.

`CancelOperation` bypasses the worker. It registers like any command, cancels the target id in the registry, and returns `Completed(OperationCancelled)` or `Failed`. Cancellation is cooperative: `commands::execute` checks the flag before dispatch, and upload and download pass the same `CancelFlag` into storage.

Mutating commands also emit `SyncStateChanged` with the applied revision and the count of running mutations. A command that reaches the worker emits it when execution starts and again when it finishes; one cancelled before starting emits it once.

```mermaid
flowchart TD
    IN["ingest loop"] --> REG["prepare: register request id"]
    REG --> CANCEL{"CancelOperation?"}
    CANCEL -- yes --> RC["run_cancel on the ingest loop"]
    CANCEL -- no --> QUEUE["worker queue"]
    QUEUE --> WORKER["one command worker thread"]
    WORKER --> EXEC["execute under CoreState"]
    EXEC --> FIN["finish: terminal event, sync change, maintenance"]
```

## Where it lives in the code

| Path | Contents | Crate page |
| --- | --- | --- |
| `crates/protocol/src/bus.rs` | `CoreHandle`, `CommandHandle`, `QueryHandle`, `CommandRequest`, `QueryEnvelope`, senders | [protocol](../crates/protocol.md) |
| `crates/protocol/src/command.rs` | `Command`, `CommandEnvelope`, `CommandKind`, `IdempotencyKey`, `classify_submission` | [protocol](../crates/protocol.md) |
| `crates/protocol/src/query.rs` | `Query`, `QueryResult`, reply payload structs | [protocol](../crates/protocol.md) |
| `crates/protocol/src/event.rs` | `RequestEvent`, `GlobalEvent` and their payloads | [protocol](../crates/protocol.md) |
| `crates/protocol/src/result.rs` | `CommandResult`, `UnlockMethod` | [protocol](../crates/protocol.md) |
| `crates/protocol/src/progress.rs` | `ProgressCoalescer` and its rate bounds | [protocol](../crates/protocol.md) |
| `crates/protocol/src/version.rs` | `ProtocolVersion`, `PROTOCOL_VERSION = 1` | [protocol](../crates/protocol.md) |
| `crates/protocol/src/catalog.rs` | `MESSAGE_CATALOG`, the frozen list of message names | [protocol](../crates/protocol.md) |
| `crates/app/src/builder/mod.rs` | Channel creation, capacities, overflow, `CoreHandle` construction | [app](../crates/app.md) |
| `crates/app/src/dispatch.rs` | Ingest loop, `prepare`, replay, cancel, worker, query handler | [app](../crates/app.md) |
| `crates/app/src/ops.rs` | `OperationRegistry`, replay lookup, cancellation, operation list | [app](../crates/app.md) |
| `crates/app/src/progress.rs` | `BusProgress`, progress coalescing, flag broadcast | [app](../crates/app.md) |
| `crates/app/src/queries/mod.rs` | Query execution and typed replies | [app](../crates/app.md) |
| `crates/ui-nsh/src/services/protocol_ui/` | Command and query poll helpers, user-facing error copy, labels | [ui-nsh](../crates/ui-nsh.md) |
| `crates/ui-nsh/src/services/daemon_command.rs` | Submit helpers used by screens | [ui-nsh](../crates/ui-nsh.md) |
| `crates/ui-nsh/src/state/events.rs` | Global event poll loop | [ui-nsh](../crates/ui-nsh.md) |
| `crates/ui-nsh/src/state/app_state.rs` | Connection state and session epochs | [ui-nsh](../crates/ui-nsh.md) |
| `crates/ui-nsh/tests/daemon_ipc.rs` | Client against an in-process daemon | [ui-nsh](../crates/ui-nsh.md) |
| `crates/ui-cli/src/backend.rs` | CLI submit and poll wrappers | [ui-cli](../crates/ui-cli.md) |
| `crates/daemon/src/main.rs` | Builds the app and serves IPC | [daemon](../crates/daemon.md) |

Key rustdoc items: [`CoreHandle`](../api/protocol/struct.CoreHandle.html), [`CommandHandle`](../api/protocol/struct.CommandHandle.html), [`CommandEnvelope`](../api/protocol/struct.CommandEnvelope.html), [`RequestEvent`](../api/protocol/enum.RequestEvent.html), [`GlobalEvent`](../api/protocol/enum.GlobalEvent.html), [`QueryHandle`](../api/protocol/struct.QueryHandle.html), [`QueryReply`](../api/protocol/enum.QueryReply.html), [`ProtocolError`](../api/protocol/enum.ProtocolError.html), [`ProgressCoalescer`](../api/protocol/struct.ProgressCoalescer.html), [`UnifsAppBuilder`](../api/app/struct.UnifsAppBuilder.html).

Contract tests: `crates/protocol/tests/bus_endpoints.rs` pins delivery, full and closed endpoints, one reply, fan-out and overflow; `idempotency.rs` pins replay identity; `crates/app/tests/core_bus/` pins replay, cancellation, queries and provider error context; `crates/ui-nsh/src/services/protocol_ui/errors.rs` pins error mapping.

```mermaid
flowchart TB
    subgraph PROTOCOL["protocol"]
        BUS["bus.rs: handles and endpoints"]
        CMD["command.rs: envelope, idempotency"]
        EVT["event.rs"]
        PRG["progress.rs: coalescer"]
    end
    subgraph APP["app"]
        BUILDER["builder: channels and capacities"]
        DISPATCH["dispatch.rs"]
        OPS["ops.rs: registry"]
        PROG["progress.rs"]
    end
    subgraph UIS["ui and daemon"]
        NSH["ui-nsh: poll helpers, events, state"]
        CLI["ui-cli: backend"]
        DAEMON["daemon: IPC server"]
    end
    BUS --> BUILDER
    CMD --> DISPATCH
    EVT --> DISPATCH
    OPS --> DISPATCH
    PRG --> PROG
    NSH --> BUS
    CLI --> BUS
    DAEMON --> BUS
```

## Rules and invariants

1. A command is answered with exactly one terminal event, and `Accepted` precedes it.
2. A request id identifies one operation. The UI never reuses an id for different work.
3. The shared command, query and event channels are bounded; only the per-request stream and the single reply slot are sized per request.
4. A query has exactly one reply, guaranteed by consuming the reply sender.
5. The core never blocks on a slow event receiver; overflow is signalled by dropping events.
6. The UI must resynchronise after an overflow. It does so by re-running the boot and destination queries.
7. Secrets never travel as text: `SecretString` redacts in `Debug`, `Display` and serde, and global events carry no secret values.
8. `ui-nsh` depends on `ipc`, `protocol` and `types` (plus NSH and tokio). It does not depend on `app` except as a test harness. `scripts/check-dependency-rules.sh` enforces client boundaries.
9. `protocol` has no runtime types. `async-channel` and `async-broadcast` keep the contract independent of tokio.
10. Message shapes, tag names and `PROTOCOL_VERSION = 1` are a frozen contract. A change needs explicit approval.

```mermaid
flowchart TD
    ID["request id"] --> ONE["one operation, never reused for different work"]
    ONE --> REG{"registry entry?"}
    REG -- "terminal recorded" --> REPLAY["Accepted then the same terminal"]
    REG -- "running" --> WAIT["Accepted then wait"]
    REG -- absent --> FIRST["first submission"]
    FIRST --> ACCEPT["Accepted always precedes"]
    ACCEPT --> TERM["exactly one terminal: Completed or Failed"]
    Q["query"] --> QREPLY["exactly one reply, sender consumed"]
    BOUND["command, query and event channels bounded"] --> DROP["overflow drops events, the core never blocks"]
```

## Limitations and trade-offs

- **One command at a time.** A long upload delays every later command, including a rename or a settings change. Queries stay responsive when `QueryContext` exists. When the worker queue is full, the ingest loop waits on it, so query intake waits too.
- **Dropping the handle does not cancel.** The core ignores the failed send and finishes the operation. Only `CancelOperation` cancels, and it is cooperative.
- **The terminal event is sent once.** A UI task that stops listening loses the result. The registry can replay it only while the entry or the database record still exists.
- **Replay ignores the command body.** The same id with a different command returns the old result. This is deliberate and tested.
- **Only mutations survive a restart.** Replaying a non-mutating id after a restart executes it again. The UI's random UUIDs make this a caller concern, not a normal path. Mutation durability is covered in [Operation journals](operation-journals.md).
- **The registry is capped at 512.** A finished non-mutating entry can be evicted; a later replay then runs the command again.
- **Shutdown abandons queued work.** The service loop stops on the shutdown signal. A request that was accepted by the channel but not yet answered may never receive a terminal event; the window is closing at that point.
- **Overflow recovery is coarse.** `ui-nsh` reloads session, operations or the current listing from later events and user actions. It does not reconstruct individual missed broadcasts.
- **Progress is throttled and lossy.** At the default rate the UI sees at most about ten updates per second per operation.
- **A closed global event stream is a disconnect in `ui-nsh`.** The header offers Try again, which reconnects the socket.
- **No runtime handshake is needed.** Clients and the daemon are built from the same workspace, so `PROTOCOL_VERSION = 1` is a constant, not a negotiation.
- **Unknown error codes use the kind hint.** `user_facing_error` has exact copy for `app.*` codes and `provider.internal`; other codes show the kind hint plus the code.

```mermaid
flowchart LR
    BUS["bus"] --> SERIAL["one command at a time: a long upload delays later commands"]
    BUS --> CANCEL["dropping the handle does not cancel; cancel is cooperative"]
    BUS --> LOST["terminal event sent once: a stopped listener loses it"]
    BUS --> REPLAY["replay ignores the command body"]
    BUS --> MEM["only mutations survive a restart"]
    BUS --> CAP["registry capped at 512, entries can be evicted"]
    BUS --> SHUT["shutdown abandons queued work"]
    BUS --> OVER["overflow recovery is coarse"]
    BUS --> PROG["progress is throttled and lossy"]
```
