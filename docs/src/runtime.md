# Runtime

## Overview

Unifs runs one process with two executors: GPUI owns the main thread and the window, and `UnifsApp` owns one tokio multi-thread runtime. All core work is reached through the message bus in [protocol](api/protocol/index.html); nothing in `ui-gpui` links `app`.

| Owner | Created at | Operates |
| --- | --- | --- |
| `UnifsAppBuilder` on the calling thread | `crates/app/src/builder/mod.rs:172-273` | Opens the database (twice when a path is set), builds the runtime, spawns the dispatch and sync tasks, returns `UnifsApp` |
| GPUI | `gpui_kit::application().run` in `crates/ui-gpui/src/lib.rs:52-55` | Main thread, window, render loop, foreground executor for `cx.spawn` tasks |
| `UnifsApp` | `crates/app/src/builder/app.rs:12-19` | Runtime, `CoreHandle`, `CoreState` lock, shutdown watch, the two `JoinHandle`s |
| tokio runtime | `crates/app/src/builder/mod.rs:199-202` | Worker pool with the default size (`new_multi_thread().enable_all()`), IO and time drivers, blocking pool |
| Command worker | `std::thread::spawn` in `crates/app/src/dispatch.rs:57`, on the first poll of the dispatch task | Every non-cancel command, one at a time |

Construction is synchronous on the caller's thread: `Database::open`, the credential-store restore in `CoreState::new` and the initial `QueryContext::sync` all complete before `desktop` hands the `CoreHandle` to the UI. The two tasks are spawned at the end of `build`; the runtime's worker threads can start them before `build` returns, and the dispatch task spawns the command worker thread on its first poll.

`UnifsApp` is the only owner of the runtime, so dropping it (including the implicit drop at the end of `desktop::main`, `crates/desktop/src/main.rs:158-168`) is the shutdown path. The `CoreHandle` the UI holds keeps the bus senders alive, but not the runtime.

The UI reaches the core only through `CoreHandle`; the ingress loop is the single reader of the command and query channels, and every arrow into `CoreState` is a `lock().await` on the same mutex.

```mermaid
flowchart TB
    UI["ui-gpui main thread<br/>render + state"]
    UITASK["GPUI foreground tasks<br/>cx.spawn"]
    CH["bus channels<br/>commands 64, queries 64"]
    ING["dispatch ingress task<br/>select on commands and queries"]
    WRK["command worker thread<br/>one command at a time"]
    QBLK["blocking query tasks<br/>spawn_blocking"]
    SYNC["sync task and poll<br/>spawn_blocking per tick"]
    CST["CoreState<br/>tokio Mutex"]
    OPS["OperationRegistry<br/>std Mutex"]
    QCTX["QueryContext<br/>second SQLite connection"]
    GEV["global broadcast<br/>256, overflow"]
    NET["provider HTTP<br/>reqwest futures"]

    UI -->|submit, query| CH
    CH -->|CommandRequest, QueryEnvelope| ING
    UI --> UITASK
    UITASK -->|await per-request and reply receivers| CH
    ING -->|CommandRequest + NewOperation, queue 64| WRK
    ING -->|QueryEnvelope| QBLK
    WRK -->|lock, held for the command| CST
    WRK -->|start, progress, finish| OPS
    WRK -->|await| NET
    QBLK -->|lock, read| QCTX
    QBLK -->|lock when no QueryContext| CST
    SYNC -->|lock, held for the poll| CST
    SYNC -->|await| NET
    CST -->|try_broadcast| GEV
    GEV -->|event| UITASK
```

## Threads and tasks

| Unit | Where | Work | Ends when |
| --- | --- | --- | --- |
| GPUI main thread | `crates/ui-gpui/src/lib.rs:52-55` | Creates `Workspace`, runs render, applies every event and command reply | `cx.quit()` or the last window closes |
| UI async tasks | `Workspace::push_task`, `crates/ui-gpui/src/shell/mod.rs:241-248` | One receiver task per submitted command, the global event loop, boot and dashboard queries | terminal event, channel close, or the task is dropped |
| Dispatch ingress | `runtime.spawn(dispatch::serve(..))`, `crates/app/src/builder/mod.rs:253-261` | Reads commands and queries, registers operations, routes cancel, replays duplicates, spawns query handlers | command/query channel closed or `shutdown.abort()` |
| Command worker | `std::thread::spawn`, `crates/app/src/dispatch.rs:57-84` | `runtime.block_on` of a select loop that runs one `run_command` at a time | shutdown watch set, worker receiver closed |
| Replay task | `tokio::spawn(replay_command(..))`, `crates/app/src/dispatch.rs:108` | Sends `Accepted`, then the stored terminal or waits for it | terminal sent |
| Query handler | `spawn_blocking`, `crates/app/src/dispatch.rs:121-123` | `runtime.block_on(handle_query(..))`, i.e. synchronous `queries::execute` | reply sent or panic |
| Sync loop | `runtime.spawn(sync_task::run(..))`, `crates/app/src/builder/mod.rs:262-263` | Sleeps one poll interval, spawns a poll, repeats | shutdown watch set |
| Sync poll | `spawn_blocking`, `crates/app/src/sync_task.rs:33-42` | Takes `CoreState` and runs `sync_flow::poll_once` | poll returns or panics |
| Provider HTTP | `reqwest` futures created in `provider-gdrive` | Executed by whichever future polls them; the IO driver comes from the runtime | response read or connection error |

`cx.spawn` runs on GPUI's foreground executor, not on the tokio runtime (the `App::spawn` implementation in the external `gpui-pre` crate); UI tasks therefore await bus channels on the main thread without blocking it. The workspace never polls with `try_next_event` or `try_receive`: each `CommandHandle`, each `QueryHandle` and the global event receiver is driven by a task that awaits `recv`, and the executor resumes it when a message arrives. The command worker is a plain OS thread, so a panic in it is not contained by tokio. Every provider call is a `ProviderFuture` (`crates/provider-api/src/traits.rs:14`) awaited by the command worker, the sync poll thread, or a caller that already holds the state lock such as `UnifsApp::scan_orphans` (`crates/app/src/builder/app.rs:73-106`).

### Locks

| Lock | Type | Taken at | Held across await |
| --- | --- | --- | --- |
| `CoreState` | `tokio::sync::Mutex` (`crates/app/src/builder/mod.rs:250`) | `dispatch::execute` (`crates/app/src/dispatch.rs:246`), `emit_sync_change` (`:229`), query-context refresh (`:220`), sync poll (`crates/app/src/sync_task.rs:35`), `UnifsApp` helpers | Yes, by design: a command or poll holds it for its whole provider interaction |
| `OperationRegistry::inner` | `std::sync::Mutex` (`crates/app/src/ops.rs:46`) | `register`, `mark_running`, `update_progress`, `finish`, `cancel`, `operations`, `running_mutations` | No |
| Registry persistence DB | `std::sync::Mutex<Database>` (`crates/app/src/ops.rs:43`) | `register` (`:79`) and `record_completion` (`:198`), both while `inner` is held | No; lock order is `inner` then DB |
| `QueryContext` fields | `std::sync::Mutex` (`crates/app/src/queries/source.rs:14-22`) | `sync` (`:47-57`), `with_db` (`:131`), flags, vault id, session state | No |
| GDrive token | `tokio::sync::Mutex` (`crates/provider-gdrive/src/auth.rs:45`) | `access_token`, `refresh_after_unauthorized` | Yes, across the token refresh request (`crates/provider-gdrive/src/auth.rs:143-150`) |
| Upload rate limiter | `std::sync::Mutex` (`crates/provider-gdrive/src/rate_limit.rs:55`) | `rate_limited_error`, `success` | No |
| `AppRng`, `SystemBrowser` | `std::sync::Mutex` (`crates/app/src/ports.rs:154,130`) | Every random draw, every browser launch | No |

## Channels

| Channel | Type | Capacity | Producer behaviour | Consumer |
| --- | --- | --- | --- | --- |
| Command | `async_channel::bounded` | 64 (`crates/app/src/builder/mod.rs:48,203`) | `CoreHandle::submit` uses `try_send`; full returns `ProtocolError::CommandBusFull` (`crates/protocol/src/bus.rs:187-191`) | Dispatch ingress |
| Query | `async_channel::bounded` | 64 (`crates/app/src/builder/mod.rs:49,204`) | `try_send`; full returns `QueryBusFull` (`crates/protocol/src/bus.rs:197-201`) | Dispatch ingress |
| Command worker hand-off | `async_channel::bounded` | Ingress capacity, i.e. 64 (`crates/app/src/dispatch.rs:37-39,50-51`) | Ingress `send(..).await`; a full channel stalls the ingress loop | Command worker |
| Per-request events | `async_channel::unbounded` | Unbounded (`crates/protocol/src/bus.rs:185`) | `RequestEventSender::send` is `try_send` and only fails once the handle is dropped (`crates/protocol/src/bus.rs:23-25`) | `CommandHandle` receiver |
| Query reply | `async_channel::bounded` | 1 (`crates/protocol/src/bus.rs:195`) | `QueryReplySender::reply/fail` use `try_send` and ignore a closed receiver (`crates/app/src/dispatch.rs:273`) | `QueryHandle` receiver |
| Global events | `async_broadcast`, overflow on | 256 (`crates/app/src/builder/mod.rs:50,205-206`) | `try_broadcast`, result ignored | Every `CoreHandle` clone's event receiver |
| Shutdown | `tokio::sync::watch` | 1 value (`crates/app/src/builder/mod.rs:251`) | `UnifsApp::shutdown` sends `true`; receivers also see channel close | Dispatch task, command worker, sync task |
| Operation terminal | `tokio::sync::watch` | 1 value per operation (`crates/app/src/ops.rs:93`) | `finish` uses `send_replace` (`crates/app/src/ops.rs:186`) | Replay task via `wait_terminal` |

Backpressure is asymmetric. `submit` and `query` never block the caller; the UI gets `CommandBusFull`/`QueryBusFull`, retries once and then surfaces the error (`crates/ui-gpui/src/state/bus.rs:86-116`). The ingress loop does block: while it awaits room in the worker hand-off it polls neither commands nor queries (`crates/app/src/dispatch.rs:103`), so a saturated worker delays query replies as well. Because the ingress loop keeps draining the command channel into the worker channel, the worst-case backlog is 64 queued in the worker channel plus 64 in the command channel plus the running command. Per-request event streams are unbounded, so a command flow can never be blocked by a slow reader; only its memory grows.

Global events are best effort: overflow evicts the oldest message, and the next `recv` returns `RecvError::Overflowed`/`ProtocolError::EventStreamOverflowed { skipped }` (`crates/protocol/src/bus.rs:209-211`). The UI treats overflow as "state may be stale", re-runs boot and reloads the session and account lists (`crates/ui-gpui/src/shell/events.rs:15-27`, `crates/ui-gpui/src/shell/transfers.rs:440-443`); a closed event stream is latched and rendered as a banner (`crates/ui-gpui/src/shell/transfers.rs:445-448`).

### Closing behaviour

| Closed end | Observed by | Result |
| --- | --- | --- |
| Command channel | `CoreHandle::submit` | `protocol.bus.command.closed` (`crates/protocol/src/bus.rs:190`, `crates/protocol/src/error.rs:233`) |
| Query channel | `CoreHandle::query` | `protocol.bus.query.closed` (`crates/protocol/src/bus.rs:200`, `crates/protocol/src/error.rs:235`) |
| Per-request event channel | `RequestEventSender::send` | `protocol.bus.request_stream.closed`, ignored by every flow (`crates/protocol/src/bus.rs:23-25`) |
| Query reply channel | `QueryHandle` receiver, or the ignored sender | `protocol.bus.query.stream_closed`; the UI maps it to an unexpected reply (`crates/protocol/src/bus.rs:113-115`, `crates/ui-gpui/src/boot.rs:90-100`) |
| Global event channel | event loop / `try_next_event` | `protocol.bus.event_stream.closed`; the UI latches the banner (`crates/protocol/src/bus.rs:208`, `crates/ui-gpui/src/shell/transfers.rs:445-448`) |
| Operation watch | `wait_terminal` | current value is `None`, so the replay task sends `request_stream.closed` (`crates/app/src/ops.rs:261-272`, `crates/app/src/dispatch.rs:170-174`) |

## Command execution

1. `Bus::submit` assigns a `RequestId` from the `IdentifierSource` port, wraps the command in a `CommandEnvelope`, creates the unbounded event channel and calls `CoreHandle::submit` (`crates/ui-gpui/src/state/bus.rs:72-102`, `crates/protocol/src/bus.rs:183-192`). The UI then spawns a reader task for that handle (`crates/ui-gpui/src/shell/commands.rs:12-33`).
2. The ingress loop takes the request and registers it (`crates/app/src/dispatch.rs:92-95`). `OperationRegistry::register` returns `New`, or `Replay` for a request id it already tracks, or `Replay` with `Failed(app.operation.finished)` when a mutating request id is already recorded in the database (`crates/app/src/ops.rs:65-130`).
3. `CancelOperation` with a `New` registration is executed inline by the ingress loop, never queued (`crates/app/src/dispatch.rs:98-105,132-157`). `Replay` goes to its own task, so a slow replay does not hold the loop (`crates/app/src/dispatch.rs:107-109,159-176`). Everything else is sent to the command worker.
4. The worker sends `RequestEvent::Accepted`, checks the cancel flag once before starting, marks the operation running and emits a `SyncStateChanged` for mutating kinds (`crates/app/src/dispatch.rs:178-205`).
5. `execute` takes the `CoreState` lock and calls `commands::execute` (`crates/app/src/dispatch.rs:239-254`), which dispatches on the command variant (`crates/app/src/commands.rs:11-99`). Progress reaches the caller through `BusProgress`, which updates the registry and sends `RequestEvent::Progress` and `GlobalEvent::OperationProgress` at the configured maximum rate (`crates/app/src/progress.rs:62-88`).
6. `OperationRegistry::finish` computes the canonical terminal event, persists completion for mutating kinds, stores the terminal and publishes it on the operation watch channel (`crates/app/src/ops.rs:153-200`).
7. For mutating kinds the worker emits a sync-state change, refreshes the query snapshot under the lock, and only then sends the terminal event to the caller (`crates/app/src/dispatch.rs:216-224`). A UI reader therefore never observes `Completed` before the projection and query snapshot are consistent.

| Property | Behaviour |
| --- | --- |
| Ordering | Exactly one `Accepted` first and exactly one terminal last on every request stream |
| Serialization | One command at a time on the single worker thread; vault writes cannot interleave |
| Idempotency | The same `RequestId` attaches to the running operation and receives only `Accepted` plus the terminal (`crates/app/src/ops.rs:71-76`) |
| Restart idempotency | A mutating request id recorded as completed is refused with `app.operation.finished` (`crates/app/src/ops.rs:77-92`) |
| Progress | Unbounded per-request stream, coalesced by `ProgressCoalescer` |
| History | `MAX_OPERATIONS` is 512; when over the limit, only terminal entries are pruned (`crates/app/src/ops.rs:16,110-128`) |

Because the worker is serial, an operation that waits on a human blocks every later command: `ConnectAccount` runs the OAuth consent loop synchronously inside the command (`crates/provider-gdrive/src/factory.rs:59-91`, default consent timeout 300 s in `crates/oauth-kit/src/session.rs:13`). Once 64 commands sit in the worker hand-off and 64 more in the command channel, `submit` starts returning `CommandBusFull`.

The diagram shows one command from submit to terminal, with the cancellation branch that a second command can trigger.

```mermaid
sequenceDiagram
    participant UI as ui-gpui
    participant Bus as CoreHandle
    participant In as dispatch ingress
    participant Reg as OperationRegistry
    participant W as command worker
    participant F as command flow
    participant Net as StorageProvider

    UI->>Bus: submit(CommandEnvelope)
    Bus-->>UI: CommandHandle (unbounded events)
    Bus->>In: CommandRequest (try_send, 64)
    In->>Reg: register(request_id, kind)
    Reg-->>In: New
    In->>W: CommandRequest + NewOperation
    W-->>UI: Accepted
    W->>Reg: mark_running
    W->>F: commands::execute under CoreState lock
    F->>Net: provider future
    Net-->>F: data
    F-->>UI: Progress (coalesced)
    UI->>Bus: submit(CancelOperation target)
    Bus->>In: CommandRequest
    In->>Reg: cancel(target)
    Reg-->>UI: Completed(OperationCancelled) on cancel stream
    F-->>W: Err(OperationCancelled) at next checkpoint
    W->>Reg: finish(target)
    W-->>UI: Failed(app.operation.cancelled) on target stream
```

Cancellation reaches the running command only through the `CancelFlag` checkpoints listed below; the cancel command's own terminal is independent of the target's.

## Queries

`CoreHandle::query` creates a one-slot reply channel and returns a `QueryHandle` immediately (`crates/protocol/src/bus.rs:194-202`). The ingress loop hands each envelope to `spawn_blocking`, which runs `handle_query` under `runtime.block_on` (`crates/app/src/dispatch.rs:115-127`). Queries are therefore concurrent and unordered; nothing serializes them except the locks they take.

Two paths exist:

| Path | When | Reads | Locks |
| --- | --- | --- | --- |
| `QueryContext` | Builder was given a database path, i.e. the real app (`crates/app/src/builder/mod.rs:207-227`) | A second SQLite connection opened on the same file, plus copied vault id, session state, flag reasons and recovery count | `QueryContext`'s own `std` mutexes |
| `CoreState` fallback | In-memory database, e.g. tests without a path | The live `CoreState` | `CoreState` async mutex (`crates/app/src/dispatch.rs:265`) |

The `QueryContext` path never takes the `CoreState` lock, so a list or search query answers while an upload holds the core. The snapshot is updated in only two places: once during build (`crates/app/src/builder/mod.rs:247-249`) and after every mutating command (`crates/app/src/dispatch.rs:219-222`). A query therefore reports the session state and flag reasons as of the last mutating command, while node, part and search data come from the shared SQLite file and see committed changes immediately.

`queries::execute` is synchronous (`crates/app/src/queries/mod.rs:63-84`), which is why it runs on a blocking thread: SQLite calls, thumbnail file reads through `LocalFiles` and the registry lock are all blocking. Queries have no cancellation path and no timeout; a dropped `QueryHandle` makes the reply `try_send` fail, which is ignored (`crates/app/src/dispatch.rs:276-284`). The UI awaits `reply_receiver().recv()` from a GPUI task (`crates/ui-gpui/src/boot.rs:94-101`), so a panicking handler closes the channel and surfaces as `QueryStreamClosed`.

## Sync task

The sync loop is one tokio task. Each iteration reads `sync.poll_interval` under the state lock, waits with `tokio::time::sleep(max(interval, 50 ms))`, then spawns a blocking poll and immediately loops (`crates/app/src/sync_task.rs:14-43`). The default interval is 60 000 ms (`crates/support/src/config/mod.rs:83`) and the clamp to 50 ms applies even though configuration accepts 1 ms (`crates/support/src/config/fields.rs:212-224`); a configuration change takes effect on the next iteration.

The blocking poll takes the `CoreState` lock for the whole poll, checks for a session, and runs `sync_flow::poll_once` (`crates/app/src/sync_task.rs:35-41`). Inside, it loads the vault store, lists change records, plans with `sync::plan_poll`, and for each planned action downloads and applies a record, pauses or resumes for rotation, or rebuilds from a snapshot (`crates/app/src/sync_flow.rs:38-120`). Failures are logged with their stable code and kind and the loop continues; the task never stops on a poll error.

Consequences that follow directly from this shape:

- Sync and commands are mutually exclusive through the same mutex, and the poll holds it across provider downloads. A long upload delays polling; a slow poll delays the next command.
- The poll runs detached (`drop(JoinHandle)`) and the loop starts its next sleep immediately (`crates/app/src/sync_task.rs:33`). If a poll outlives the interval, further polls queue on the mutex, so the number of pending blocking tasks grows with the backlog.
- Sync-originated state changes are published as `GlobalEvent::SyncStateChanged` with the applied revision and the count of running mutations (`crates/app/src/sync_flow.rs:13-19`); they are not written to the per-request streams.
- `sleep_ms` (`crates/app/src/sleep.rs:3-6`) is not used here; the loop calls `tokio::time::sleep` directly, so the injected `Clock` does not control poll pacing.

## Cancellation and shutdown

`CancelOperation { target_request_id }` is a command like any other for the UI, but the ingress loop executes it immediately: it sends `Accepted`, calls `OperationRegistry::cancel`, and finishes itself with `Completed(OperationCancelled { target_request_id })` or `Failed` carrying `app.operation.not_found` / `app.operation.finished` (`crates/app/src/dispatch.rs:132-157`, `crates/app/src/ops.rs:202-216`). `cancel` sets the target's `CancelFlag` (`Arc<AtomicBool>`, `crates/provider-api/src/traits.rs:16-35`) and marks its state `Cancelled`; it never sends an event to the target's stream.

The target observes the flag at its own checkpoints and returns `AppError::OperationCancelled`; `finish` sees the `Cancelled` state and canonicalises the terminal to `Failed(app.operation.cancelled)` even if the flow reported another error (`crates/app/src/ops.rs:156-173`). A target that already finished makes the cancel command fail with `app.operation.finished`; an unknown id fails with `app.operation.not_found`.

| Checkpoint | Location |
| --- | --- |
| Before the flow starts | `crates/app/src/commands.rs:18-20`, and `crates/app/src/dispatch.rs:193-201` for a cancel that landed while queued |
| Per uploaded file | `crates/app/src/files/upload.rs:58-61` |
| Before every storage retry | `crates/app/src/storage_adapters/mod.rs:50-56` via `crates/storage/src/ports.rs:99-105` |
| Before each upload piece | `crates/provider-gdrive/src/upload.rs:213-215` |
| Per download chunk, and between response chunks | `crates/provider-gdrive/src/download.rs:29-31,50-54` |
| Four points inside a Drive page listing | `crates/provider-gdrive/src/provider/mod.rs:306-326` |
| Waiting for the OAuth loopback callback | `crates/provider-gdrive/src/factory.rs:210-215`; the loopback port polls the flag every `oauth.cancel_poll_interval` (250 ms default, `crates/oauth-kit/src/session.rs:17`) |

Commands that perform no remote I/O — rename, move, create folder, settings — have no checkpoint and complete before their cancel is observed; `CancelOperation` then reports `app.operation.finished`. OAuth consent is the only flow that polls the flag while it waits rather than between steps.

Shutdown is not a graceful drain. `UnifsApp::shutdown` sends `true` on the watch, aborts the dispatch and sync tasks, and calls `runtime.shutdown_background()` (`crates/app/src/builder/app.rs:128-135`), which returns without waiting for blocking tasks. The command worker is an OS thread, so `abort` does not touch it: it sees the watch only between commands and finishes the command it is running first (`crates/app/src/dispatch.rs:60-65`). Anything still running when `main` returns is killed with the process; the only recovery for an interrupted upload is the operation journal, not the runtime.

Dropping `UnifsApp` sends the watch signal, aborts the two tasks and shuts the runtime down without waiting for the command in flight.

```mermaid
sequenceDiagram
    participant UI as ui-gpui
    participant App as UnifsApp
    participant In as dispatch ingress
    participant W as command worker
    participant S as sync task
    participant RT as tokio runtime

    Note over App: window closed, main returns
    UI->>App: drop
    App->>In: watch true, abort
    App->>S: watch true, abort
    App->>W: watch true
    W-->>W: finish current command, then exit loop
    App->>RT: shutdown_background
    RT-->>RT: tasks dropped, blocking tasks not awaited
```

## Rules and invariants

- One `Accepted` and one terminal per request stream, in that order; a terminal comes from `OperationRegistry::finish` or, for a request id refused at registration, from the failure built in `prepare` (`crates/app/src/dispatch.rs:24-35`, `:139,155,196,216,224`).
- Commands are serialized by the single worker; queries never take the `CoreState` lock when a `QueryContext` exists.
- The `CoreState` mutex is the only thing that serializes vault mutations, sync polls, and the fallback query path; no code takes it twice on one thread.
- The registry lock is always taken before its persistence lock, never the reverse (`crates/app/src/ops.rs:70-80,154-199`).
- Channel sends from the UI are `try_send`; only the ingress loop awaits channel capacity, and only for the worker hand-off.
- Global events are best-effort and never carry secrets; secrets travel only in `SecretString`/`SecretBytes` command payloads and are zeroized by their owners.
- Provider HTTP is awaited, never spawned fire-and-forget, so a cancelled command stops issuing requests at its next checkpoint.
- Time, randomness, files, browser and credential store enter the core through the ports in `crates/app/src/ports.rs:14-54`; the UI gets its clock, identifiers and dialogs from `UiPorts` (`crates/ui-gpui/src/lib.rs:22-24`); the tokio timer in `sync_task` is the one exception.

## Limitations

- Shutdown is abrupt: `runtime.shutdown_background()` does not wait, `spawn_blocking` poll and query tasks are not abortable once started, and an in-flight upload or download is simply abandoned (`crates/app/src/builder/app.rs:132-134`). Window close does not submit `CancelOperation`; it calls `cx.quit()` directly (`crates/ui-gpui/src/shell/close.rs:131-136`).
- A panic in the command worker kills that thread; the ingress loop then fails its next worker send and exits (`crates/app/src/dispatch.rs:103-104`), after which `submit` returns `protocol.bus.command.closed`. No supervisor restarts either the thread or the dispatch task.
- A panic in the sync loop task ends polling for the life of the process; the stored `JoinHandle` is never awaited, so only the panic message on stderr records it (`crates/app/src/builder/mod.rs:262`, `crates/app/src/builder/app.rs:18`). A panic in a detached poll task is caught by tokio, the join handle is dropped, and the next tick spawns another poll.
- One command worker means one long operation blocks everything, including vault creation and unlock; `ConnectAccount` can occupy it for up to the consent timeout while every other command waits behind it.
- The sync poll holds the `CoreState` lock across network calls, so its latency is added to whatever command is waiting, and polls that outlive their interval pile up as blocking tasks queued on the mutex (`crates/app/src/sync_task.rs:33-42`).
- Query concurrency is unbounded: every query is its own blocking task, up to tokio's default blocking-pool limit of 512 threads, with no admission control or timeout (`crates/app/src/dispatch.rs:121`).
- `QueryContext` is a snapshot copied only at build and after mutating commands (`crates/app/src/dispatch.rs:219-222`); a download is a non-mutation, so the flag it records (`crates/app/src/files/download.rs:121`) is not visible to `GetFile` until the next mutating command, although `GlobalEvent::FileFlagged` reaches the UI at once.
- The same snapshot holds `session_state`, and the unlock commands are classified as non-mutations (`crates/app/src/ops.rs:251-259`), so a boot query issued between a successful unlock and the next mutating command reports `Locked` (`crates/app/src/queries/source.rs:160-163`).
- The registry prune only removes terminal entries, so more than 512 live operations keep the map above `MAX_OPERATIONS` (`crates/app/src/ops.rs:110-124`).
- If the worker hand-off send fails because the worker thread is gone, the ingress loop breaks after the operation was registered (`crates/app/src/dispatch.rs:95-104`); that `RequestId` keeps a registered operation with no terminal, and its caller receives no events at all.
- The UI keeps at most 64 task handles and drops the oldest first (`crates/ui-gpui/src/shell/mod.rs:241-248`); dropping a GPUI task cancels its future, so the boot task and the event loop, pushed first at startup (`crates/ui-gpui/src/shell/mod.rs:206-207`), are the first evicted once enough tasks have been pushed.
- Every `CoreHandle` clone clones the broadcast receiver (`crates/protocol/src/bus.rs:163-177`), and the handle held by `Workspace` itself (`crates/ui-gpui/src/shell/mod.rs:74`) is never read. A queued message is only removed once every receiver has consumed it, so after enough events the 256-slot queue stays full; each later send then evicts the oldest event and the reader task receives `Overflowed` instead of it (`crates/protocol/src/bus.rs:204-213`, `crates/ui-gpui/src/shell/events.rs:15-27`).
- `refresh_after_unauthorized` holds the account's token mutex across the refresh HTTP request (`crates/provider-gdrive/src/auth.rs:143-165`), so concurrent calls on one account wait for the refresh rather than refreshing in parallel.

## Related pages

- [Architecture](architecture.md)
- [UI and core message bus](concepts/ui-bus.md)
- [Sync protocol](concepts/sync-protocol.md)
- [Ports and injection](concepts/ports-and-injection.md)
- [Error model](concepts/error-model.md)
- [app crate](crates/app.md)
- [ui-gpui crate](crates/ui-gpui.md)
- [desktop crate](crates/desktop.md)
- [provider-gdrive crate](crates/provider-gdrive.md)
- [Glossary](glossary.md)
