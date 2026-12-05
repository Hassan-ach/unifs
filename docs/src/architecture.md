# Architecture

Unifs is split into layers with one direction of dependency. The UI knows only the bus protocol. The core (`app`) owns the runtime and all state. Providers implement one trait and know nothing about the vault.

## Layers

| Layer | Crates | Rule |
| --- | --- | --- |
| Base | `types`, `support` | No I/O, no other workspace crate above this layer. |
| Domain logic | `vfs`, `crypto`, `vault`, `db`, `media`, `storage`, `sync` | Pure logic or a single resource; no UI, no provider implementation. |
| Contract | `protocol`, `provider-api` | Types shared across a boundary. |
| Adapters | `oauth-kit`, `credstore`, `provider-gdrive`, `provider-local` | Talk to the outside world behind a trait. |
| Orchestration | `app` | The only crate that wires engines, adapters and ports together. |
| UI | `ui-gpui` | Depends only on `protocol` and `types`. |
| Binary | `desktop` | Composition root; starts `app` and `ui-gpui`. |

`scripts/check-dependency-rules.sh` enforces four rules: no crate except `desktop` depends on `ui-gpui`; `ui-gpui` depends only on `protocol` and `types`; engine crates never depend on a provider implementation in normal dependencies, though `storage` and `sync` use `provider-local` in dev-dependencies; nothing but dev-dependencies uses `testkit`.

This diagram shows the four runtime layers and the only direction calls travel: the UI submits bus messages, the core runs engines, and a provider adapter performs cloud I/O.

```mermaid
flowchart TB
    UI["ui-gpui"]
    BUS["protocol (message bus)"]
    CORE["app (core runtime)"]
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

`app` is the only crate that crosses from engines to adapters. `ui-gpui` cannot reach the adapters at all.

## Crate dependency graph

Solid edges point from a workspace dependency to the crate that uses it; dotted edges are the optional `desktop` feature that enables the local provider.

```mermaid
graph TD
    types --> db
    support --> db
    types --> app
    support --> app
    protocol --> app
    provider_api --> app
    oauth_kit --> app
    provider_gdrive --> app
    provider_local --> app
    credstore --> app
    crypto --> app
    vault --> app
    db --> app
    media --> app
    storage --> app
    sync --> app
    vfs --> app
    provider_api --> testkit
    support --> testkit
    types --> testkit
    app --> desktop
    provider_api -.-> desktop
    provider_local -.-> desktop
    types --> desktop
    ui_gpui --> desktop
    types --> support
    types --> storage
    support --> storage
    provider_api --> storage
    crypto --> storage
    protocol --> ui_gpui
    types --> ui_gpui
    types --> protocol
    types --> provider_api
    support --> provider_api
    types --> sync
    support --> sync
    provider_api --> sync
    vault --> sync
    support --> credstore
    types --> credstore
    types --> crypto
    support --> crypto
    oauth_kit --> provider_gdrive
    provider_api --> provider_gdrive
    support --> provider_gdrive
    types --> vault
    support --> vault
    crypto --> vault
    provider_api --> provider_local
    crypto --> provider_local
    support --> provider_local
    types --> provider_local
    types --> media
    types --> vfs
    support --> oauth_kit
    types --> oauth_kit
    app["app"]
    credstore["credstore"]
    crypto["crypto"]
    db["db"]
    desktop["desktop"]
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
    ui_gpui["ui-gpui"]
    vault["vault"]
    vfs["vfs"]
```

## Startup

`desktop` parses configuration, builds `UnifsApp` through `UnifsAppBuilder`, and hands the resulting `CoreHandle` to `ui-gpui::run_with_outcome`. The builder creates:

- the tokio multi-thread runtime that lives inside `UnifsApp`;
- the SQLite `Database`, either file-backed or in memory;
- an optional `ProviderFactory` (Google Drive by default, a local factory with `dev-local-provider`);
- the service ports: `Clock`, `Rng`, `LocalFiles`, `Browser`, `CredStore`, `VideoFrameDecoder`;
- the three bus channels;
- the dispatch task and the periodic sync task.

`UnifsApp` owns the runtime. Dropping it signals shutdown, stops the tasks and shuts the runtime down.

## Command flow

A command is one unit of user intent that can produce progress and always ends with exactly one terminal event.

```mermaid
sequenceDiagram
    participant UI as ui-gpui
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
    participant UI as ui-gpui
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

Queries use a separate bounded channel from commands, so a slow read cannot delay a write and a busy write queue cannot delay the UI's list rendering.

## Global events

State that changes outside a request is published on one broadcast channel as `GlobalEvent`: sync state, account status, flagged files, recovery status, vault unlocked. The broadcast channel is configured with `set_overflow(true)`; a consumer that falls behind gets `EventStreamOverflowed { skipped }` instead of blocking the producer. The UI treats overflow as a signal to re-query.

## Sync

`app::sync_task` wakes every `sync.poll_interval` while a session exists and runs one poll under the `CoreState` lock. A poll fetches vault heads, decides which revision won, downloads and applies records, and updates the projection. Conflict handling and rebase live in `sync`; the network calls go through `provider-api`. See [Sync protocol](concepts/sync-protocol.md).

## Where state lives

| State | Owner | Persisted as |
| --- | --- | --- |
| Unlocked session, envelope, key material | `app::CoreState` | memory only; secrets zeroized on drop |
| Vault metadata | `vault` objects in provider storage | encrypted, compressed CBOR container |
| Local projection | `db` (`rusqlite`) | SQLite file under the app data directory |
| Credentials (OAuth refresh tokens) | `credstore` | OS keyring |
| Journals for interrupted operations | `db` | SQLite rows, encoded with `app::journal_codec` |
| Configuration | `support::AppConfig` | parsed from `config.toml` by `app::config_file` |

## Design constraints visible in the layout

- `ui-gpui` cannot call the core directly; every interaction is a `Command` or `Query` value. This keeps a headless test harness possible and lets the UI be tested with a fake bus.
- `app` is the only crate that knows both a provider factory and the vault. Engines receive ports as trait objects or as data.
- `provider-api` has no dependency on `crypto`, `vault` or `db`, so a provider cannot read vault metadata or encryption keys.
- Time, randomness, network, filesystem, credential store, browser and dialogs enter through traits. Decision functions in `sync`, `storage` and `vault` take their inputs as plain values and return plans.

## Related pages

- [UI and core message bus](concepts/ui-bus.md)
- [Provider abstraction](concepts/provider-abstraction.md)
- [Error model](concepts/error-model.md)
- [Runtime](runtime.md)
- [Data layout](data-layout.md)
- [Crate pages](crates/types.md)
