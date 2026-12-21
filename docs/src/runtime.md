# Runtime

## Overview

Unifs runs the core in `unifsd`. `UnifsApp` owns one tokio multi-thread runtime. Clients reach all core work through the message bus in [protocol](api/protocol/index.html) over IPC.

| Owner | Created at | Operates |
| --- | --- | --- |
| `UnifsAppBuilder` on the calling thread | `crates/app/src/builder/mod.rs:173-281` | Opens the database, shares a clone with the query context when a path is set, builds the runtime, spawns the dispatch and sync tasks, returns `UnifsApp` |
| CLI client | `crates/ui-cli` | Connects over IPC, submits commands, prints results |
| `UnifsApp` | `crates/app/src/builder/app.rs:12-19` | Runtime, `CoreHandle`, `CoreState` lock, shutdown watch, the two `JoinHandle`s |
| tokio runtime | `crates/app/src/builder/mod.rs:213-216` | Worker pool with the default size (`new_multi_thread().enable_all()`), IO and time drivers, blocking pool |
| Command worker | `std::thread::spawn` in `crates/app/src/dispatch.rs:57`, on the first poll of the dispatch task | Every non-cancel command, one at a time |

Construction is synchronous on the caller's thread: `Database::open`, the credential-store restore in `CoreState::new` and the initial `QueryContext::sync` (`crates/app/src/builder/mod.rs:212,241-257`) all complete before `daemon` serves IPC. The two tasks are spawned at the end of `build`; the runtime's worker threads can start them before `build` returns, and the dispatch task spawns the command worker thread on its first poll.

`UnifsApp` is the only owner of the runtime, so dropping it is the shutdown path. The `CoreHandle` a client holds keeps the bus senders alive, but not the runtime.

The UI reaches the core only through `CoreHandle`; the ingress loop is the single reader of the command and query channels, and every arrow into `CoreState` is a `lock().await` on the same mutex.

```mermaid
flowchart TB
    UI["ui-cli / ui-nsh"]
    UITASK["IPC client poll loop"]
    CH["bus channels<br/>commands 128, queries 128"]
    ING["dispatch ingress task<br/>select on commands and queries"]
    WRK["command worker thread<br/>one command at a time"]
    QBLK["blocking query tasks<br/>spawn_blocking"]
    SYNC["sync task and poll<br/>spawn_blocking per tick"]
    CST["CoreState<br/>tokio Mutex"]
    OPS["OperationRegistry<br/>std Mutex"]
    QCTX["QueryContext<br/>shared Database handle"]
    GEV["global broadcast<br/>512, overflow"]
    NET["provider HTTP<br/>reqwest futures"]

    UI -->|submit, query| CH
    CH -->|CommandRequest, QueryEnvelope| ING
    UI --> UITASK
    UITASK -->|await per-request and reply receivers| CH
    ING -->|CommandRequest + NewOperation, queue 128| WRK
    ING -->|QueryEnvelope| QBLK
    WRK -->|lock per vault or db step| CST
    WRK -->|start, progress, finish| OPS
    WRK -->|await| NET
    QBLK -->|lock, read| QCTX
    QBLK -->|lock when no QueryContext| CST
    SYNC -->|lock for prepare and apply| CST
    SYNC -->|await| NET
    CST -->|try_broadcast| GEV
    GEV -->|event| UITASK
```

## Threads and tasks

| Unit | Where | Work | Ends when |
| --- | --- | --- | --- |
| NSH UI thread | `crates/ui-nsh/src/lib.rs` | Renders the window; never awaits IPC | process exit |
| Client IPC tasks | `crates/ui-nsh/src/services/protocol_ui/`, `crates/ui-nsh/src/state/events.rs`, `crates/ui-cli/src/backend.rs` | Poll with `try_next_event` / `try_receive` plus a short sleep or interval, so the window thread is not blocked | terminal event, timeout, or disconnect |
| Dispatch ingress | `runtime.spawn(dispatch::serve(..))`, `crates/app/src/builder/mod.rs:261-269` | Reads commands and queries, registers operations, routes cancel, replays duplicates, spawns query handlers | command/query channel closed or `shutdown.abort()` |
| Command worker | `std::thread::spawn`, `crates/app/src/dispatch.rs:57-84` | `runtime.block_on` of a select loop that runs one `run_command` at a time | shutdown watch set, worker receiver closed |
| Replay task | `tokio::spawn(replay_command(..))`, `crates/app/src/dispatch.rs:108` | Sends `Accepted`, then the stored terminal or waits for it | terminal sent |
| Query handler | `spawn_blocking`, `crates/app/src/dispatch.rs:121-123` | `runtime.block_on(handle_query(..))`, i.e. synchronous `queries::execute` | reply sent or panic |
| Sync loop | `runtime.spawn(sync_task::run(..))`, `crates/app/src/builder/mod.rs:270-271` | Sleeps one poll interval, runs one poll, repeats | shutdown watch set |
| Sync poll | `spawn_blocking`, `crates/app/src/sync_task.rs:39-85` | Prepares under `CoreState`, plans outside the lock, applies under it again | poll returns or panics |
| Provider HTTP | `reqwest` futures created in `provider-gdrive` | Executed by whichever future polls them; the IO driver comes from the runtime | response read or connection error |

`ui-nsh` and `ui-cli` poll IPC handles (`try_next_event`, `try_receive`) from spawned tasks with a short sleep, so the NSH window thread never blocks on the daemon. Global events are drained on a 200 ms interval (`crates/ui-nsh/src/state/events.rs`). The command worker is a plain OS thread, so a panic in it is not contained by tokio. Every provider call is a `ProviderFuture` (`crates/provider-api/src/traits.rs:14`) awaited by the command worker, the sync poll thread, or a caller that already holds the state lock such as `UnifsApp::scan_orphans` (`crates/app/src/builder/app.rs:77-110`).

```mermaid
flowchart TB
    RT["tokio runtime owned by UnifsApp"]
    ING["dispatch ingress task"]
    WRK["command worker OS thread"]
    REP["replay tasks"]
    Q["blocking query tasks"]
    SY["sync task"]
    SP["blocking sync poll"]
    RT --> ING
    RT --> SY
    ING -->|"hand-off"| WRK
    ING --> REP
    ING --> Q
    SY --> SP
```

### Locks

| Lock | Type | Taken at | Held across await |
| --- | --- | --- | --- |
| `CoreState` | `tokio::sync::Mutex` (`crates/app/src/builder/mod.rs:258`) | `dispatch::execute` (`crates/app/src/dispatch.rs:252`), `emit_sync_change` (`:235`), query-context refresh (`:222`), sync poll (`crates/app/src/sync_task.rs:41`, released at `:54`, re-taken at `:56`), `UnifsApp` helpers | Yes where held: flows re-acquire it around each vault or database step; the sync poll releases it while planning and downloading, then re-takes it to apply |
| `OperationRegistry::inner` | `std::sync::Mutex` (`crates/app/src/ops.rs:47`) | `register`, `mark_running`, `update_progress`, `finish`, `cancel`, `operations`, `running_mutations` | No |
| Registry persistence DB | `std::sync::Mutex<Database>` (`crates/app/src/ops.rs:48`) | `register` (`:80`) and `record_completion` (`:200`), both while `inner` is held | No; lock order is `inner` then DB |
| `QueryContext` fields | `std::sync::Mutex` (`crates/app/src/queries/source.rs:14-23`) | `sync` (`:47-57`), `with_db` (`:131-137`), flags, vault id, session state | No |
| GDrive token | `tokio::sync::Mutex` (`crates/provider-gdrive/src/auth.rs:45`) | `access_token` (`:140`), `refresh_after_unauthorized` (`:152`) | Yes, across the token refresh request (`crates/provider-gdrive/src/auth.rs:168-208`) |
| Upload rate limiter | `std::sync::Mutex` (`crates/provider-gdrive/src/rate_limit.rs:55`) | `rate_limited_error`, `success` | No |
| `AppRng`, `SystemBrowser` | `std::sync::Mutex` (`crates/app/src/ports.rs:154,130`) | Every random draw, every browser launch | No |

## Channels

| Channel | Type | Capacity | Producer behaviour | Consumer |
| --- | --- | --- | --- | --- |
| Command | `async_channel::bounded` | 64 by default, 128 in the daemon (`crates/app/src/builder/mod.rs:42-43,76-78,217`) | `CoreHandle::submit` uses `try_send`; full returns `ProtocolError::CommandBusFull` (`crates/protocol/src/bus.rs:191-199`) | Dispatch ingress |
| Query | `async_channel::bounded` | 64 by default, 128 in the daemon (`crates/app/src/builder/mod.rs:42-43,76-78,218`) | `try_send`; full returns `QueryBusFull` (`crates/protocol/src/bus.rs:202-210`) | Dispatch ingress |
| Command worker hand-off | `async_channel::bounded` | Ingress capacity, i.e. 128 in the daemon (`crates/app/src/dispatch.rs:37-39,50-51`) | Ingress `send(..).await`; a full channel stalls the ingress loop | Command worker |
| Per-request events | `async_channel::unbounded` | Unbounded (`crates/protocol/src/bus.rs:193`) | `RequestEventSender::send` is `try_send` and only fails once the handle is dropped (`crates/protocol/src/bus.rs:23-25`) | `CommandHandle` receiver |
| Query reply | `async_channel::bounded` | 1 (`crates/protocol/src/bus.rs:203`) | `QueryReplySender::reply/fail` use `try_send` and ignore a closed receiver (`crates/protocol/src/bus.rs:117-119`, `crates/app/src/dispatch.rs:277`) | `QueryHandle` receiver |
| Global events | `async_broadcast`, overflow on | 256 by default, 512 in the daemon (`crates/app/src/builder/mod.rs:44,76-78,219-220`) | `try_broadcast`, result ignored | Every `CoreHandle` clone's event receiver |
| Shutdown | `tokio::sync::watch` | 1 value (`crates/app/src/builder/mod.rs:259`) | `UnifsApp::shutdown` sends `true`; receivers also see channel close | Dispatch task, command worker, sync task |
| Operation terminal | `tokio::sync::watch` | 1 value per operation (`crates/app/src/ops.rs:94`) | `finish` uses `send_replace` (`crates/app/src/ops.rs:188`) | Replay task via `wait_terminal` |

```mermaid
flowchart LR
    UI["clients"] -->|"try_send"| CMD["command channel<br/>128 in the daemon"]
    UI -->|"try_send"| QRY["query channel<br/>128 in the daemon"]
    CMD --> ING["dispatch ingress"]
    QRY --> ING
    ING -->|"await send"| HAND["worker hand-off<br/>same capacity"]
    HAND --> W["command worker"]
    W --> EV["per-request events<br/>unbounded"]
    ING --> QR["query reply<br/>1 slot"]
    W --> CORE["CoreState.global<br/>broadcast"]
    CORE --> GEV["global events<br/>512 in the daemon"]
```

Backpressure is asymmetric. `submit` and `query` never block the caller; a full queue returns `CommandBusFull`/`QueryBusFull`. The ingress loop does block: while it awaits room in the worker hand-off it polls neither commands nor queries (`crates/app/src/dispatch.rs:103`), so a saturated worker delays query replies as well. Because the ingress loop keeps draining the command channel into the worker channel, the worst-case backlog is one worker-channel capacity plus one command channel (256 commands in the daemon, 128 with the defaults) plus the running command. Per-request event streams are unbounded, so a command flow can never be blocked by a slow reader; only its memory grows.

Global events are best effort: overflow evicts the oldest message, and the next poll returns `TryRecvError::Overflowed`/`ProtocolError::EventStreamOverflowed { skipped }` (`crates/protocol/src/bus.rs:217-219`). `ui-nsh` polls `try_next_event` on an interval and, on vault, account, recovery, progress or listing-related events, bumps session, operations or listing epochs so the visible page reloads (`crates/ui-nsh/src/state/events.rs`). A poll error while connected is shown as a connection failure.

### Closing behaviour

| Closed end | Observed by | Result |
| --- | --- | --- |
| Command channel | `CoreHandle::submit` | `protocol.bus.command.closed` (`crates/protocol/src/bus.rs:198`, `crates/protocol/src/error.rs:233`) |
| Query channel | `CoreHandle::query` | `protocol.bus.query.closed` (`crates/protocol/src/bus.rs:208`, `crates/protocol/src/error.rs:235`) |
| Per-request event channel | `RequestEventSender::send` | `protocol.bus.request_stream.closed`, ignored by every flow (`crates/protocol/src/bus.rs:23-25`) |
| Query reply channel | `QueryHandle` receiver, or the ignored sender | `protocol.bus.query.stream_closed`; clients map it to a failed query (`crates/protocol/src/bus.rs:117-119`, `crates/ui-nsh/src/services/protocol_ui/`) |
| Global event channel | event poll / `try_next_event` | `protocol.bus.event_stream.closed`; `ui-nsh` treats a poll error as a disconnect (`crates/protocol/src/bus.rs:216`, `crates/ui-nsh/src/state/events.rs`) |
| Operation watch | `wait_terminal` | current value is `None`, so the replay task sends `request_stream.closed` (`crates/app/src/ops.rs:288-299`, `crates/app/src/dispatch.rs:170-174`) |

## Command execution

1. A client assigns a `RequestId`, wraps the command in a `CommandEnvelope`, and calls `CoreHandle::submit` (`crates/protocol/src/bus.rs:191-200`). `ui-nsh` and `ui-cli` then poll that handle until a terminal event or a timeout (`crates/ui-nsh/src/services/protocol_ui/`, `crates/ui-cli/src/backend.rs`).
2. The ingress loop takes the request and registers it (`crates/app/src/dispatch.rs:92-95`). `OperationRegistry::register` returns `New`, or `Replay` for a request id it already tracks, or `Replay` with `Failed(app.operation.finished)` when a mutating request id is already recorded in the database (`crates/app/src/ops.rs:66-132`).
3. `CancelOperation` with a `New` registration is executed inline by the ingress loop, never queued (`crates/app/src/dispatch.rs:98-105,132-157`). `Replay` goes to its own task, so a slow replay does not hold the loop (`crates/app/src/dispatch.rs:107-109,159-176`). Everything else is sent to the command worker.
4. The worker sends `RequestEvent::Accepted`, checks the cancel flag once before starting, marks the operation running and emits a `SyncStateChanged` for mutating kinds (`crates/app/src/dispatch.rs:178-205`).
5. `execute` takes the `CoreState` lock to read the vault id and calls `commands::execute` (`crates/app/src/dispatch.rs:245-258`), which dispatches on the command variant (`crates/app/src/commands.rs:14-201`). Progress reaches the caller through `BusProgress`, which updates the registry and sends `RequestEvent::Progress` and `GlobalEvent::OperationProgress` at the configured maximum rate (`crates/app/src/progress.rs:63-87`).
6. `OperationRegistry::finish` computes the canonical terminal event, persists completion for mutating kinds, stores the terminal and publishes it on the operation watch channel (`crates/app/src/ops.rs:155-193`).
7. For mutating kinds the worker emits a sync-state change, refreshes the query snapshot under the lock, and only then sends the terminal event to the caller (`crates/app/src/dispatch.rs:217-225`). A UI reader therefore never observes `Completed` before the projection and query snapshot are consistent.

| Property | Behaviour |
| --- | --- |
| Ordering | Exactly one `Accepted` first and exactly one terminal last on every request stream |
| Serialization | One command at a time on the single worker thread; vault writes cannot interleave |
| Idempotency | The same `RequestId` attaches to the running operation and receives only `Accepted` plus the terminal (`crates/app/src/ops.rs:72-79`) |
| Restart idempotency | A mutating request id recorded as completed is refused with `app.operation.finished` (`crates/app/src/ops.rs:78-93`) |
| Progress | Unbounded per-request stream, coalesced by `ProgressCoalescer` |
| History | `MAX_OPERATIONS` is 512; when over the limit, only terminal entries are pruned (`crates/app/src/ops.rs:16,112-130`) |

Because the worker is serial, an operation that waits on a human blocks every later command: `ConnectAccount` runs the OAuth consent loop synchronously inside the command (`crates/provider-gdrive/src/factory.rs:63-96`, default consent timeout 300 s in `crates/oauth-kit/src/session.rs:13`). Once the worker hand-off and the command channel are full, `submit` starts returning `CommandBusFull`.

The diagram shows one command from submit to terminal, with the cancellation branch that a second command can trigger.

```mermaid
sequenceDiagram
    participant UI as ui-cli
    participant Bus as CoreHandle
    participant In as dispatch ingress
    participant Reg as OperationRegistry
    participant W as command worker
    participant F as command flow
    participant Net as StorageProvider

    UI->>Bus: submit(CommandEnvelope)
    Bus-->>UI: CommandHandle (unbounded events)
    Bus->>In: CommandRequest (try_send, 128)
    In->>Reg: register(request_id, kind)
    Reg-->>In: New
    In->>W: CommandRequest + NewOperation
    W-->>UI: Accepted
    W->>Reg: mark_running
    W->>F: commands::execute (locks per step)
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

`CoreHandle::query` creates a one-slot reply channel and returns a `QueryHandle` immediately (`crates/protocol/src/bus.rs:202-210`). The ingress loop hands each envelope to `spawn_blocking`, which runs `handle_query` under `runtime.block_on` (`crates/app/src/dispatch.rs:115-127`). Queries are therefore concurrent and unordered; nothing serializes them except the locks they take.

Two paths exist:

| Path | When | Reads | Locks |
| --- | --- | --- | --- |
| `QueryContext` | Builder was given a database path, i.e. the real app (`crates/app/src/builder/mod.rs:226-235`) | A clone of the shared `Database` handle (one `Arc<Mutex<Connection>>`), plus copied vault id, session state, flag reasons and the recovery-presence flag | `QueryContext`'s own `std` mutexes |
| `CoreState` fallback | In-memory database, e.g. tests without a path | The live `CoreState` | `CoreState` async mutex (`crates/app/src/dispatch.rs:282-288`) |

The `QueryContext` path takes the `CoreState` lock only for `GetSessionState` while the snapshot reports `NoVault`: the handler then probes the connected accounts' Vault and Recovery locations to tell Unlock from Create, caches the outcome in `CoreState`, and refreshes the snapshot (`crates/app/src/dispatch.rs:266-281`). Every other query stays lock-free, so a list or search query answers while an upload holds the core. It still shares the one SQLite connection, so it can wait on the database mutex behind a write. The snapshot is updated in only two places: once during build (`crates/app/src/builder/mod.rs:255-257`) and after every mutating command (`crates/app/src/dispatch.rs:221-224`). A query therefore reports the session state and flag reasons as of the last mutating command, while node, part and search data come from the shared SQLite file and see committed changes immediately.

`queries::execute` is synchronous (`crates/app/src/queries/mod.rs:67`), which is why it runs on a blocking thread: SQLite calls, thumbnail file reads through `LocalFiles` and the registry lock are all blocking. Queries have no cancellation path on the core; a dropped `QueryHandle` makes the reply `try_send` fail, which is ignored (`crates/app/src/dispatch.rs:277-288`). Clients poll `try_receive` with a timeout (`crates/ui-nsh/src/services/protocol_ui/`, `crates/ui-cli/src/backend.rs`); a panicking handler closes the channel and surfaces as `QueryStreamClosed`.

```mermaid
flowchart LR
    UI["client"] -->|"query, try_send"| CH["query channel<br/>128 in the daemon"]
    CH --> ING["dispatch ingress"]
    ING --> BLK["spawn_blocking"]
    BLK --> CTX{"QueryContext?"}
    CTX -->|"yes: database path"| QCTX["QueryContext<br/>own std mutexes"]
    CTX -->|"no: in-memory"| CST["CoreState<br/>tokio mutex"]
    QCTX --> DB[("unifs.sqlite")]
    CST --> DB
    QCTX --> REP["one-slot reply"]
    CST --> REP
    REP --> UI
```

## Sync task

The sync loop is one tokio task. Each iteration reads `sync.poll_interval` under the state lock, waits with `tokio::time::sleep(max(interval, 50 ms))` (or exits on shutdown), then runs one blocking poll and awaits it before looping (`crates/app/src/sync_task.rs:16-89`). The default interval is 60 000 ms (`crates/support/src/config/mod.rs:83`) and the clamp to 50 ms applies even though configuration accepts 1 ms (`crates/support/src/config/fields.rs:211-224`); a configuration change takes effect on the next iteration.

The blocking poll is split into three phases (`crates/app/src/sync_task.rs:39-85`):

1. Under the `CoreState` lock, `sync_flow::prepare` checks for a session and captures a `PollSnapshot`: vault store, applied log, rotation observation, keys, decode limits and revisions (`crates/app/src/sync_flow.rs:69-101`).
2. With the lock released, `sync_flow::plan` lists change records and downloads and decodes whatever `sync::plan_poll` decides is needed (`crates/app/src/sync_flow.rs:103-165`).
3. Under the lock again, `sync_flow::apply` applies records, pauses or resumes for rotation, or rebuilds from a snapshot (`crates/app/src/sync_flow.rs:167-262`).

`maintenance::run_backup` runs after the lock is released again. `sync_flow::poll_once`, which chains the three phases, is now compiled only for tests. Failures are logged with their stable code and kind, an `Offline` sync state is broadcast, and the loop continues; the task never stops on a poll error.

Consequences that follow directly from this shape:

- Sync and commands are mutually exclusive only while either holds the mutex: the prepare and apply phases. Provider downloads during planning happen outside it, so a slow poll does not block commands while it plans, but a long upload delays the locked phases.
- One poll runs at a time: the loop awaits the blocking task before sleeping again (`crates/app/src/sync_task.rs:39-85`), so polls cannot pile up on the mutex.
- Sync-originated state changes are published as `GlobalEvent::SyncStateChanged` with the applied revision and the count of running mutations (`crates/app/src/sync_flow.rs:15-21`); they are not written to the per-request streams. The loop also emits `Idle` when a previously offline poll recovers and `Offline` on failure (`crates/app/src/sync_task.rs:61-73,92-98`).
- `sleep_ms` (`crates/app/src/sleep.rs:4-6`) is not used here; the loop calls `tokio::time::sleep` directly, so the injected `Clock` does not control poll pacing.

```mermaid
sequenceDiagram
    participant T as sync task
    participant S as CoreState lock
    participant P as sync_flow::prepare
    participant N as provider
    participant A as sync_flow::apply

    loop every poll interval
        T->>S: lock, read interval
        T->>T: sleep max(interval, 50 ms)
        T->>S: lock
        T->>P: prepare (list vault objects)
        P-->>T: PollSnapshot
        T->>S: unlock
        T->>N: plan (download records)
        N-->>T: PollWork
        T->>S: lock again
        T->>A: apply (projection, rebuild)
        T->>S: unlock
        T->>T: maintenance::run_backup
    end
```

## Cancellation and shutdown

`CancelOperation { target_request_id }` is a command like any other for the UI, but the ingress loop executes it immediately: it sends `Accepted`, calls `OperationRegistry::cancel`, and finishes itself with `Completed(OperationCancelled { target_request_id })` or `Failed` carrying `app.operation.not_found` / `app.operation.finished` (`crates/app/src/dispatch.rs:132-157`, `crates/app/src/ops.rs:204-218`). `cancel` sets the target's `CancelFlag` (`Arc<AtomicBool>`, `crates/provider-api/src/traits.rs:16-35`) and marks its state `Cancelled`; it never sends an event to the target's stream.

The target observes the flag at its own checkpoints and returns `AppError::OperationCancelled`; `finish` sees the `Cancelled` state and canonicalises the terminal to `Failed(app.operation.cancelled)` even if the flow reported another error (`crates/app/src/ops.rs:158-175`). A target that already finished makes the cancel command fail with `app.operation.finished`; an unknown id fails with `app.operation.not_found`.

| Checkpoint | Location |
| --- | --- |
| Before the flow starts | `crates/app/src/commands.rs:21-23`, and `crates/app/src/dispatch.rs:193-201` for a cancel that landed while queued |
| Per uploaded file | `crates/app/src/files/upload.rs:330-332` |
| Before every storage retry | `crates/app/src/storage_adapters/mod.rs:50-55` via `crates/storage/src/ports.rs:102` |
| Before each upload piece | `crates/provider-gdrive/src/upload.rs:213-215` |
| Per download chunk, and between response chunks | `crates/provider-gdrive/src/download.rs:51-53,66-68` |
| Four points inside a Drive page listing | `crates/provider-gdrive/src/provider/mod.rs:321-341` |
| Waiting for the OAuth loopback callback | `crates/provider-gdrive/src/factory.rs:210-215`; the loopback port polls the flag every `oauth.cancel_poll_interval` (250 ms default, `crates/oauth-kit/src/session.rs:17`) |

Commands that perform no remote I/O — rename, move, create folder, settings — have no checkpoint and complete before their cancel is observed; `CancelOperation` then reports `app.operation.finished`. OAuth consent is the only flow that polls the flag while it waits rather than between steps.

Shutdown is not a graceful drain. `UnifsApp::shutdown` sends `true` on the watch, aborts the dispatch and sync tasks, and calls `runtime.shutdown_background()` (`crates/app/src/builder/app.rs:132-139`), which returns without waiting for blocking tasks. The command worker is an OS thread, so `abort` does not touch it: it sees the watch only between commands and finishes the command it is running first (`crates/app/src/dispatch.rs:60-65`). Anything still running when `main` returns is killed with the process; the only recovery for an interrupted upload is the operation journal, not the runtime.

Dropping `UnifsApp` sends the watch signal, aborts the two tasks and shuts the runtime down without waiting for the command in flight.

```mermaid
sequenceDiagram
    participant UI as ui-cli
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

- One `Accepted` and one terminal per request stream, in that order; a terminal comes from `OperationRegistry::finish` or, for a request id refused at registration, from the failure built in `prepare` (`crates/app/src/dispatch.rs:24-35`), sent by `run_cancel` (`:156`), `replay_command` (`:175`) or `run_command` (`:196,225`).
- Commands are serialized by the single worker; queries take the `CoreState` lock only for the cloud-vault probe behind `GetSessionState` when the `QueryContext` reports `NoVault`.
- The `CoreState` mutex is the only thing that serializes vault mutations, sync polls, and the fallback query path; no code takes it twice on one thread.
- The registry lock is always taken before its persistence lock, never the reverse (`crates/app/src/ops.rs:71-92,156-200`).
- Channel sends from the UI are `try_send`; only the ingress loop awaits channel capacity, and only for the worker hand-off.
- Global events are best-effort and never carry secrets; secrets travel only in `SecretString`/`SecretBytes` command payloads and are zeroized by their owners.
- Provider HTTP is awaited, never spawned fire-and-forget, so a cancelled command stops issuing requests at its next checkpoint.
- Time, randomness, files, browser and credential store enter the core through the ports in `crates/app/src/ports.rs:14-54`. Clients do not inject those ports; they talk only over IPC. The tokio timer in `sync_task` is the one exception to the injected clock.

```mermaid
flowchart TB
    WRK["command worker"] -->|"locks per step"| CST["CoreState<br/>tokio Mutex"]
    SY["sync task"] -->|"locks to prepare and apply"| CST
    QF["fallback query"] -->|"locks"| CST
    QX["QueryContext query<br/>separate std mutexes"]
    REG["OperationRegistry.inner<br/>std Mutex"] -->|"always taken first"| PDB["registry persistence DB<br/>std Mutex"]
    CST --> SER["serializes vault mutations,<br/>sync polls, fallback queries"]
```

## Limitations

- Shutdown is abrupt: `runtime.shutdown_background()` does not wait, `spawn_blocking` poll and query tasks are not abortable once started, and an in-flight upload or download is simply abandoned (`crates/app/src/builder/app.rs:136-138`). Closing the desktop window does not submit `CancelOperation`.
- A panic in the command worker kills that thread; the ingress loop then fails its next worker send and exits (`crates/app/src/dispatch.rs:103-104`), after which `submit` returns `protocol.bus.command.closed`. No supervisor restarts either the thread or the dispatch task.
- A panic in the sync loop task ends polling for the life of the process; the stored `JoinHandle` is never awaited, so only the panic message on stderr records it (`crates/app/src/builder/mod.rs:270`, `crates/app/src/builder/app.rs:18`). A panic inside the blocking poll is caught by tokio: the join result is discarded and the loop continues (`crates/app/src/sync_task.rs:39-88`).
- One command worker means one long operation blocks everything, including vault creation and unlock; `ConnectAccount` can occupy it for up to the consent timeout while every other command waits behind it.
- The sync poll re-takes the `CoreState` lock for its apply phase, which can download rebuild data, so its locked latency is added to whatever command is waiting; the loop awaits each poll, so a slow poll delays the next one instead of piling up (`crates/app/src/sync_task.rs:39-85`).
- Query concurrency is unbounded: every query is its own blocking task, up to tokio's default blocking-pool limit of 512 threads, with no admission control or timeout (`crates/app/src/dispatch.rs:121-123`).
- `QueryContext` is a snapshot copied only at build and after mutating commands (`crates/app/src/dispatch.rs:221-224`); a download is a non-mutation, so the flag it records (`crates/app/src/files/download.rs:168`) is not visible to `GetFile` until the next mutating command, although `GlobalEvent::FileFlagged` reaches the UI at once.
- The same snapshot holds `session_state`, and the unlock commands are classified as non-mutations (`crates/app/src/ops.rs:278-286`), so a boot query issued between a successful unlock and the next mutating command reports `Locked` (`crates/app/src/queries/source.rs:163-166`).
- The registry prune only removes terminal entries, so more than 512 live operations keep the map above `MAX_OPERATIONS` (`crates/app/src/ops.rs:112-130`).
- If the worker hand-off send fails because the worker thread is gone, the ingress loop breaks after the operation was registered (`crates/app/src/dispatch.rs:95-104`); that `RequestId` keeps a registered operation with no terminal, and its caller receives no events at all.
- Every `CoreHandle` clone clones the broadcast receiver (`crates/protocol/src/bus.rs:171-176`). A queued message is only removed once every receiver has consumed it, so after enough events the broadcast queue stays full; each later send then evicts the oldest event and the next poll receives `Overflowed` instead of it (`crates/protocol/src/bus.rs:212-221`).
- `refresh_after_unauthorized` holds the account's token mutex across the refresh HTTP request (`crates/provider-gdrive/src/auth.rs:152-165`), so concurrent calls on one account wait for the refresh rather than refreshing in parallel.

```mermaid
flowchart LR
    L["Known limits"]
    L --> SD["Shutdown is abrupt<br/>in-flight I/O abandoned"]
    L --> PN["Panics are not contained<br/>worker thread, sync task"]
    L --> SR["One worker serializes<br/>every command"]
    L --> SL["Sync apply holds<br/>the CoreState lock"]
    L --> QB["Queries: unbounded blocking<br/>and a stale snapshot"]
    L --> BF["Backpressure and registry<br/>overflow evicts, prune keeps live"]
```

## Related pages

- [Architecture](architecture.md)
- [UI and core message bus](concepts/ui-bus.md)
- [Sync protocol](concepts/sync-protocol.md)
- [Ports and injection](concepts/ports-and-injection.md)
- [Error model](concepts/error-model.md)
- [app crate](crates/app.md)
- [ui-cli crate](crates/ui-cli.md)
- [ui-nsh crate](crates/ui-nsh.md)
- [provider-gdrive crate](crates/provider-gdrive.md)
- [Glossary](glossary.md)
