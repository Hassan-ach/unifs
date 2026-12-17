# Architecture

Unifs is split into layers with one direction of dependency. The UI knows only the bus protocol. The core (`app`) owns the runtime and all state. Providers implement one trait and know nothing about the vault.

## Layers

| Layer | Crates | Rule |
| --- | --- | --- |
| Base | `types`, `support` | No I/O; only depends on crates in this layer. |
| Domain logic | `vfs`, `crypto`, `vault`, `db`, `media`, `storage`, `sync` | Pure logic or a single resource; no UI, no provider implementation. |
| Contract | `protocol`, `provider-api` | Types shared across a boundary. |
| Adapters | `oauth-kit`, `credstore`, `provider-gdrive`, `provider-local` | Talk to the outside world behind a trait. |
| Orchestration | `app` | The only crate that wires engines, adapters and ports together. |
| Client | `ui-cli`, `ui-nsh` | Talk to the daemon over IPC using `protocol` types (`ui-cli` terminal, `ui-nsh` NSH desktop). |
| Transport | `ipc` | WebSocket framing and client/server connections over a Unix socket or optional TCP. |
| Test support | `testkit` | Dev-only provider contract suite, fixtures, fake clock and RNG. |
| Binary | `daemon` | Composition root; starts `app` and serves IPC. |

`scripts/check-dependency-rules.sh` enforces that engine crates never depend on a provider implementation in normal dependencies, though `storage` and `sync` use `provider-local` in dev-dependencies; nothing but dev-dependencies uses `testkit`.

This diagram shows the four runtime layers and the only direction calls travel: the CLI submits bus messages, the core runs engines, and a provider adapter performs cloud I/O.

```mermaid
flowchart TB
    UI["ui-cli / ui-nsh"]
    BUS["protocol (message bus over IPC)"]
    CORE["app (core runtime in unifsd)"]
    ENGINES["engines: vault, crypto, db, storage, sync, vfs, media"]
    ADAPTERS["adapters: provider-api, oauth-kit, credstore"]
    GDRIVE["provider-gdrive"]
    LOCAL["provider-local (dev/test)"]
    CLOUD[("Google Drive")]

    UI -->|commands, queries| BUS
    BUS -->|events, replies| UI
    BUS --> CORE
    CORE --> ENGINES
    CORE --> ADAPTERS
    ADAPTERS --> GDRIVE
    ADAPTERS --> LOCAL
    GDRIVE --> CLOUD
```

`app` is the only crate that crosses from engines to adapters. In normal dependencies, client crates cannot reach the adapters at all; `ui-cli` has provider crates only as dev-dependencies.

## Crate dependency graph

Solid edges point from a workspace dependency to the crate that uses it; dotted edges are dev-dependencies. Regenerate from the `Cargo.toml` files when dependencies change.

```mermaid
graph TD
    app --> daemon
    app --> ipc
    app -.-> ui_cli
    app -.-> ui_nsh
    credstore --> app
    crypto --> app
    crypto --> provider_local
    crypto --> storage
    crypto --> vault
    db --> app
    ipc --> daemon
    ipc --> ui_cli
    ipc --> ui_nsh
    media --> app
    oauth_kit --> app
    oauth_kit --> provider_gdrive
    protocol --> app
    protocol -.-> daemon
    protocol --> ipc
    protocol --> ui_cli
    protocol --> ui_nsh
    provider_api --> app
    provider_api --> provider_gdrive
    provider_api --> provider_local
    provider_api --> storage
    provider_api --> sync
    provider_api --> testkit
    provider_api -.-> ui_cli
    provider_gdrive --> app
    provider_local --> app
    provider_local -.-> storage
    provider_local -.-> sync
    provider_local -.-> testkit
    provider_local -.-> ui_cli
    storage --> app
    support --> app
    support --> credstore
    support --> crypto
    support --> db
    support --> oauth_kit
    support --> provider_api
    support --> provider_gdrive
    support --> provider_local
    support --> storage
    support --> sync
    support --> testkit
    support --> vault
    sync --> app
    testkit -.-> app
    testkit -.-> storage
    testkit -.-> sync
    types --> app
    types --> credstore
    types --> crypto
    types --> db
    types --> ipc
    types --> media
    types --> oauth_kit
    types --> protocol
    types --> provider_api
    types -.-> provider_gdrive
    types --> provider_local
    types --> storage
    types --> support
    types --> sync
    types --> testkit
    types --> ui_cli
    types --> ui_nsh
    types --> vault
    types --> vfs
    vault --> app
    vault --> sync
    vfs --> app
    app["app"]
    credstore["credstore"]
    crypto["crypto"]
    db["db"]
    daemon["daemon"]
    ipc["ipc"]
    media["media"]
    oauth_kit["oauth-kit"]
    protocol["protocol"]
    provider_api["provider-api"]
    provider_gdrive["provider-gdrive"]
    provider_local["provider-local"]
    storage["storage"]
    support["support"]
    sync["sync"]
    testkit["testkit"]
    types["types"]
    ui_cli["ui-cli"]
    ui_nsh["ui-nsh"]
    vault["vault"]
    vfs["vfs"]
```

## Startup

`daemon` creates the data directory, loads configuration through `bootstrap_daemon`, builds `UnifsApp` through `UnifsAppBuilder`, and serves `CoreHandle` to clients over IPC. The builder creates:

- the tokio multi-thread runtime that lives inside `UnifsApp`;
- the SQLite `Database`, either file-backed or in memory;
- an optional `ProviderFactory`: Google Drive when `[gdrive]` credentials are configured, the local factory in a `dev-local-provider` build, and none otherwise;
- the service ports: `Clock`, `Rng`, `LocalFiles`, `Browser`, `CredStore`, `VideoFrameDecoder`;
- the three bus channels;
- the dispatch task and the periodic sync task.

```mermaid
flowchart TB
    MAIN["daemon::main<br/>unifsd"]
    BOOT["bootstrap_daemon<br/>create data dir, load_config"]
    BUILDER["UnifsAppBuilder::daemon<br/>bus 128 / 128 / 512"]
    BUILD["build"]
    DB["Database<br/>unifs.sqlite"]
    RT["tokio multi-thread runtime"]
    STATE["CoreState + OperationRegistry"]
    CH["command, query, event channels"]
    TASKS["dispatch::serve + sync_task::run"]
    HANDLE["CoreHandle"]
    IPC["ipc Server<br/>Unix socket, optional TCP"]
    MAIN --> BOOT --> BUILDER --> BUILD
    BUILD --> DB
    BUILD --> RT
    BUILD --> STATE
    BUILD --> CH
    RT --> TASKS
    CH --> TASKS
    STATE --> TASKS
    BUILD --> HANDLE
    HANDLE --> IPC
```

`UnifsApp` owns the runtime. Dropping it signals shutdown, stops the tasks and shuts the runtime down.

## Command flow

A command is one unit of user intent that can produce progress and always ends with exactly one terminal event.

```mermaid
sequenceDiagram
    participant UI as client
    participant Bus as protocol::CoreHandle
    participant Dispatch as app::dispatch
    participant Reg as OperationRegistry
    participant Flow as command flow
    participant Prov as StorageProvider

    UI->>Bus: submit(CommandEnvelope)
    Bus->>Dispatch: CommandRequest + per-request event channel
    Dispatch->>Reg: register(request_id, kind)
    Reg-->>Dispatch: New | Replay
    Dispatch->>Flow: run command (worker)
    Flow-->>UI: RequestEvent::Accepted
    Flow->>Prov: upload / download / list
    Prov-->>Flow: data
    Flow-->>UI: RequestEvent::Progress
    Flow-->>UI: RequestEvent::Completed(CommandResult)
```

- `CoreHandle::submit` is non-blocking. A full command queue returns `ProtocolError::CommandBusFull`.
- Each request has its own unbounded event channel, so progress for one command cannot block another.
- `OperationRegistry` makes submission idempotent per `RequestId`. A repeated request id attaches to the existing operation; if it has already finished, the terminal event is replayed.
- `CancelOperation` is handled inline, not on the command worker, so it can stop the target.
- Commands run on one worker thread, so command flows execute one at a time and cannot interleave vault writes.

The dispatch task sends `Prepared::Replay` requests to their own task, so a slow replay does not hold the ingress loop.

## Data flow from UI to cloud

An upload shows the full path; the same shape applies to a download, a vault commit and a sync poll.

```mermaid
sequenceDiagram
    participant UI as client
    participant Bus as protocol
    participant App as app::dispatch
    participant St as storage
    participant API as provider-api
    participant GD as provider-gdrive
    participant Cloud as Google Drive

    UI->>Bus: Command::UploadFiles
    Bus->>App: CommandRequest
    App->>St: upload_stream(StreamingUploadRequest, ...)
    St->>API: begin_upload / send_piece / finish
    API->>GD: StorageProvider call
    GD->>Cloud: HTTPS request
    Cloud-->>GD: response
    GD-->>API: UploadSession / UploadToken
    API-->>St: stored part + provider checksum
    St-->>App: UploadOutcome
    App->>App: commit change record to vault
    App-->>UI: Completed(UploadCompleted)
```

The UI never receives provider errors directly. `app` maps every error to `ErrorDto` with a stable code and kind; see [Error model](concepts/error-model.md).

## Query flow

Queries are read-only and never mutate the vault. `CoreHandle::query` creates a one-slot reply channel and returns a `QueryHandle`. The dispatch loop runs each query on a blocking thread (`spawn_blocking`) and answers with `QueryReply::Ok(QueryResult)` or `QueryReply::Failed(ErrorDto)`. Queries read the SQLite projection, not the vault objects.

```mermaid
sequenceDiagram
    participant UI as client
    participant Bus as protocol::CoreHandle
    participant In as dispatch ingress
    participant Blk as spawn_blocking
    participant Q as queries::execute
    participant DB as SQLite projection

    UI->>Bus: query(Query)
    Bus-->>UI: QueryHandle (one-slot reply)
    Bus->>In: QueryEnvelope (try_send, 128)
    In->>Blk: spawn_blocking(handle_query)
    Blk->>Q: execute with QueryContext or CoreState
    Q->>DB: read projection
    DB-->>Q: rows
    Q-->>UI: QueryReply::Ok or QueryReply::Failed
```

Queries use a separate bounded channel from commands, so a slow read cannot delay a write and a busy write queue cannot delay the UI's list rendering.

## Global events

State that changes outside a request is published on one broadcast channel as `GlobalEvent`: sync state, account status, flagged files, recovery status, vault unlocked. The broadcast channel is configured with `set_overflow(true)`; a consumer that falls behind gets `EventStreamOverflowed { skipped }` instead of blocking the producer. `ui-nsh` treats that poll error like any other while connected and shows it as a connection failure.

```mermaid
flowchart LR
    APP["app producers<br/>sync task, dispatch, vault flows"]
    BUS["global broadcast<br/>overflow on"]
    CLI["ui-cli receiver"]
    NSH["ui-nsh poll loop"]
    OVF["lagging consumer:<br/>EventStreamOverflowed"]
    APP -->|"try_broadcast"| BUS
    BUS --> CLI
    BUS --> NSH
    BUS -.-> OVF
```

## Sync

`app::sync_task` wakes every `sync.poll_interval` while a session exists. Each tick prepares a poll under the `CoreState` lock (vault object listing and session snapshot), releases the lock while `sync::plan_poll` decides what to apply and the needed records are downloaded, then re-takes the lock to apply the work. Backup maintenance runs after the lock is released. Conflict handling and rebase live in `sync`; the network calls go through `provider-api`. See [Sync protocol](concepts/sync-protocol.md).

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

## Where state lives

| State | Owner | Persisted as |
| --- | --- | --- |
| Unlocked session, envelope, key material | `app::CoreState` | memory only; secrets zeroized on drop |
| Vault metadata | `vault` objects in provider storage | encrypted, compressed CBOR container |
| Local projection | `db` (`rusqlite`) | SQLite file under the app data directory |
| Credentials (OAuth refresh tokens) | `credstore` | OS keyring |
| Journals for interrupted operations | `db` | SQLite rows, encoded with `app::journal_codec` |
| Configuration | `support::AppConfig` | parsed from `config.toml` by `app::config_file` |

```mermaid
flowchart TB
    subgraph MEM["Memory only"]
        CS["app::CoreState<br/>session, envelope, key material<br/>zeroized on drop"]
    end
    subgraph CLOUD["Provider storage"]
        VO["vault objects<br/>encrypted, compressed CBOR"]
    end
    subgraph LOCAL["Local device"]
        DB["db: SQLite file<br/>projection, journals"]
        KR["credstore: OS keyring<br/>OAuth refresh tokens"]
        CFG["support::AppConfig<br/>from config.toml"]
    end
    VO -->|"rebuild and replay"| DB
    CFG -->|"loaded at startup"| CS
```

## Design constraints visible in the layout

- Clients cannot call the core directly; every interaction is a `Command` or `Query` value sent over IPC. This keeps a headless test harness possible.
- `app` is the only crate that knows both a provider factory and the vault. Engines receive ports as trait objects or as data.
- `provider-api` has no dependency on `crypto`, `vault` or `db`, so a provider cannot read vault metadata or encryption keys.
- Time, randomness, network, filesystem, credential store, browser and video decoding enter through traits. Decision functions in `sync`, `storage` and `vault` take their inputs as plain values and return plans.

```mermaid
flowchart TB
    UI["ui-cli / ui-nsh"] -->|"Command or Query over IPC"| APP["app"]
    APP --> VC["vault, crypto, db"]
    APP --> IO["storage, sync, vfs, media"]
    APP --> FAC["ProviderFactory"]
    FAC --> PROV["provider implementations"]
    PROV --> PAPI["provider-api"]
    PAPI -.->|"no dependency"| VC
    APP --> PORTS["ports as traits<br/>Clock, Rng, LocalFiles, Browser,<br/>CredStore, VideoFrameDecoder"]
    PORTS --> IMPL["production implementations"]
```

## Related pages

- [UI and core message bus](concepts/ui-bus.md)
- [Provider abstraction](concepts/provider-abstraction.md)
- [Error model](concepts/error-model.md)
- [Runtime](runtime.md)
- [Data layout](data-layout.md)
- [Crate pages](crates/types.md)
