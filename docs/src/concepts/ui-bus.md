# UI and core message bus

## What it is

The bus is the only connection between the user interface and the core. It carries commands from `ui-gpui` and `ui-cli` to `app`, queries in the same direction with one reply each, and global events in the opposite direction. Every message type and both channel endpoints live in `protocol`; each UI depends on the workspace crates `protocol` and `types`, and on nothing below them.

## Why the project uses it

- The dependency rules forbid `ui-gpui` from importing `app`, `db`, `vault`, `crypto` or a provider. The bus is the only vocabulary the two sides share, so the UI cannot reach into engine state even by accident.
- Engine work must not run on the UI thread. A command hands work to the core and returns immediately with a handle; the UI keeps rendering while the core works.
- Failures become data. A failed command arrives as `ErrorDto` on its own stream, so the UI can show a message and stay alive. See [Error model](error-model.md).
- Work survives a retry. The UI chooses a request id before submitting, and the core treats a repeated id as a replay instead of repeating the side effect.
- Tests use the same endpoints as production. `FakeCore` scripts request events and query replies through real `async_channel` and `async_broadcast` values.

## How it works in Unifs

### The five channels

| Family | Direction | Channel | Default capacity | Payload |
| --- | --- | --- | --- | --- |
| Command | UI → core | `async_channel::bounded` | 64 | `CommandRequest` (envelope plus `RequestEventSender`) |
| Request events | core → UI | `async_channel::unbounded` | per request | `RequestEvent` |
| Query | UI → core | `async_channel::bounded` | 64 | `QueryEnvelope` (query plus `QueryReplySender`) |
| Query reply | core → UI | `async_channel::bounded(1)` | per query | `QueryReply` |
| Global event | core → every UI receiver | `async_broadcast` | 256 | `GlobalEvent` |

`UnifsAppBuilder` sets those defaults and rejects a zero capacity with `app.config.bus`. `with_bus_capacity` overrides them. `CoreHandle` holds the command and query senders and the event receiver; `app` keeps the opposite ends.

### Submitting a command

1. `Bus::submit` asks the injected `IdentifierSource` for a request id, builds `CommandEnvelope::new(request_id, command)` and calls `CoreHandle::submit`. The identifier source is a port; see [Ports and injection](ports-and-injection.md).
2. The desktop identifier source returns a random UUID v4. `submit_with_id` exists for callers that must keep an id, but the workspace always submits a fresh id.
3. `CoreHandle::submit` creates an unbounded event channel for this request, wraps it with the envelope in a `CommandRequest`, and `try_send`s that on the command channel.
4. A full command channel returns `ProtocolError::CommandBusFull`. `Bus::submit` retries once and returns a `Failure::Bus` if the second attempt is also full. A closed channel returns `CommandBusClosed` with no retry.
5. `dispatch::serve` calls `prepare`, which registers the request id in the operation registry.
6. A first submission goes to the command worker, except `CancelOperation`, which is handled on the ingest loop so it can cancel a command that is already running.
7. The worker sends `Accepted`, checks the cancellation flag, marks the operation running, executes under the `CoreState` lock, and ends with `Completed` or `Failed`.

The UI stores the returned `RequestId` to `Intent` mapping, clones the handle's receiver, and spawns one task per command. The task applies each event and stops at the terminal one.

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

### Queries

There are ten queries, from `ListFolder` to `GetThumbnail`. `CoreHandle::query` creates a one-reply channel, sends a `QueryEnvelope`, and returns a `QueryHandle`.

`QueryReplySender::reply` and `QueryReplySender::fail` take `self`, so a second reply cannot be written. `QueryHandle::try_receive` returns `Ok(None)` while the sender is alive with no reply, `Ok(Some(reply))` once, and `QueryStreamClosed` after that. The UI awaits `reply_receiver().recv()` in `boot::query` and turns a closed stream into `QueryStreamClosed`.

`app` answers each query in a `spawn_blocking` task. When the app has a persistent database, a `QueryContext` holds its own connection and answers without locking `CoreState`; otherwise the query locks `CoreState`. Queries therefore do not queue behind a long command when the context exists, though both still use SQLite's own locking.

### Global events

`GlobalEvent` broadcasts state changes that are not tied to one request:

- `SyncStateChanged`, `AccountStatusChanged`, `FileFlagged`, `RecoveryStatusChanged`
- `VaultLocked`, `VaultUnlocked`
- `OperationProgress`

`app` enables overflow on the broadcast channel and emits with `try_broadcast`, ignoring the result. A slow receiver loses events instead of stalling the core.

`ui-gpui` clones the receiver once in `start_events` and awaits `recv()`. On a receive error it calls `events.is_closed()`:

- closed: the window shows a persistent banner and never resubscribes;
- not closed: the error was an overflow. The workspace calls `recover_from_overflow`, which clears the loaded flag and re-runs the boot queries (session, accounts, dashboard, listing).

The catalog message for `protocol.bus.event_stream.overflowed` exists, but the UI does not poll `CoreHandle::try_next_event`; overflow reaches it only as the broadcast receive error.

### Idempotency and replay

`CommandEnvelope::idempotency_key` is the request id. `classify_submission` compares identifiers only: the same id is `Replay`, a different id is `FirstSubmission`, whatever the command body says.

`OperationRegistry::register` holds one entry per request id: kind, state, progress, cancel flag, terminal event, a `watch` sender and a sequence number. Its behavior:

| Situation | Result |
| --- | --- |
| Id already in memory, terminal recorded | `Accepted`, then that terminal event again |
| Id already in memory, still running | `Accepted`, then wait on the `watch` channel for the original terminal |
| Id absent, mutating command, database says the id completed | `Accepted`, then `Failed(app.operation.finished)` |
| Id absent, non-mutating command | Treated as a first submission |
| Registry or database lookup fails | `Accepted`, then `Failed` with the lookup error |

`is_mutation` is everything except `UnlockVault`, `UnlockWithRecoveryKey`, `DownloadFile` and `CancelOperation`. When a persistent database is open, a mutating command records completion in it, so the refusal survives a restart. Non-mutating commands are remembered only in memory, so after a restart the same id executes again.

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
| `crates/ui-gpui/src/state/bus.rs` | `Bus`, `Submission`, `Failure`, one retry on a full channel | [ui-gpui](../crates/ui-gpui.md) |
| `crates/ui-gpui/src/shell/commands.rs` | `submit`, per-command event task, intent dispatch, terminal handling | [ui-gpui](../crates/ui-gpui.md) |
| `crates/ui-gpui/src/shell/events.rs` | Global event task, overflow and closed-stream handling | [ui-gpui](../crates/ui-gpui.md) |
| `crates/ui-gpui/src/shell/transfers.rs` | `recover_from_overflow`, events-closed flag, operation progress | [ui-gpui](../crates/ui-gpui.md) |
| `crates/ui-gpui/src/boot.rs` | Awaits one query reply | [ui-gpui](../crates/ui-gpui.md) |
| `crates/ui-gpui/src/testing.rs` | `FakeCore`, scripted commands and queries, overflow helper | [ui-gpui](../crates/ui-gpui.md) |
| `crates/desktop/src/main.rs` | Builds the app, passes `app.handle()` to the UI, sets the exit code | [desktop](../crates/desktop.md) |

Key rustdoc items: [`CoreHandle`](../api/protocol/struct.CoreHandle.html), [`CommandHandle`](../api/protocol/struct.CommandHandle.html), [`CommandEnvelope`](../api/protocol/struct.CommandEnvelope.html), [`RequestEvent`](../api/protocol/enum.RequestEvent.html), [`GlobalEvent`](../api/protocol/enum.GlobalEvent.html), [`QueryHandle`](../api/protocol/struct.QueryHandle.html), [`QueryReply`](../api/protocol/enum.QueryReply.html), [`ProtocolError`](../api/protocol/enum.ProtocolError.html), [`ProgressCoalescer`](../api/protocol/struct.ProgressCoalescer.html), [`UnifsAppBuilder`](../api/app/struct.UnifsAppBuilder.html), [`Bus`](../api/ui_gpui/state/bus/struct.Bus.html), [`Failure`](../api/ui_gpui/state/bus/enum.Failure.html).

Contract tests: `crates/protocol/tests/bus_endpoints.rs` pins delivery, full and closed endpoints, one reply, fan-out and overflow; `idempotency.rs` pins replay identity; `crates/app/tests/core_bus/` pins replay, cancellation, queries and provider error context; `crates/ui-gpui/src/state/bus/tests.rs` and `shell/tests/events.rs` pin the UI side.

## Rules and invariants

1. A command is answered with exactly one terminal event, and `Accepted` precedes it.
2. A request id identifies one operation. The UI never reuses an id for different work.
3. The shared command, query and event channels are bounded; only the per-request stream and the single reply slot are sized per request.
4. A query has exactly one reply, guaranteed by consuming the reply sender.
5. The core never blocks on a slow event receiver; overflow is signalled by dropping events.
6. The UI must resynchronise after an overflow. It does so by re-running the boot and destination queries.
7. Secrets never travel as text: `SecretString` redacts in `Debug`, `Display` and serde, and global events carry no secret values.
8. `ui-gpui` depends on the workspace crates `protocol` and `types` only. `scripts/check-dependency-rules.sh` enforces it.
9. `protocol` has no runtime types. `async-channel` and `async-broadcast` keep the contract independent of tokio.
10. Message shapes, tag names and `PROTOCOL_VERSION = 1` are a frozen contract. A change needs explicit approval.

## Limitations and trade-offs

- **One command at a time.** A long upload delays every later command, including a rename or a settings change. Queries stay responsive when `QueryContext` exists. When the worker queue is full, the ingest loop waits on it, so query intake waits too.
- **Dropping the handle does not cancel.** The core ignores the failed send and finishes the operation. Only `CancelOperation` cancels, and it is cooperative.
- **The terminal event is sent once.** A UI task that stops listening loses the result. The registry can replay it only while the entry or the database record still exists.
- **Replay ignores the command body.** The same id with a different command returns the old result. This is deliberate and tested.
- **Only mutations survive a restart.** Replaying a non-mutating id after a restart executes it again. The UI's random UUIDs make this a caller concern, not a normal path. Mutation durability is covered in [Operation journals](operation-journals.md).
- **The registry is capped at 512.** A finished non-mutating entry can be evicted; a later replay then runs the command again.
- **Shutdown abandons queued work.** The service loop stops on the shutdown signal. A request that was accepted by the channel but not yet answered may never receive a terminal event; the window is closing at that point.
- **Overflow recovery is coarse.** It re-reads session, accounts, dashboard and the current listing. It does not reconcile individual missed events.
- **Progress is throttled and lossy.** At the default rate the UI sees at most about ten updates per second per operation.
- **The UI keeps at most 64 tasks.** `push_task` drops the oldest task when the list grows past 64, including any receiver that task owns, and finished tasks are not pruned. Long sessions can therefore drop a listener while its work continues in the core.
- **A closed global event stream is terminal in the UI.** The banner says to restart; there is no resubscription call.
- **No runtime handshake is needed.** Both ends are compiled into one binary, so the protocol version is a constant, not a negotiation.
- **UI error codes are reused as fallbacks.** When a terminal `Completed` does not match the result the intent expects, the workspace usually reports `RequestStreamClosed` ("An operation ended without a result") instead of a distinct mismatch code.
