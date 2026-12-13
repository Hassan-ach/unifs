# Introduction

Unifs is a Rust desktop application that presents several cloud storage accounts as one virtual drive. File metadata lives in a single encrypted vault stored in the user's cloud accounts. File contents can be encrypted per file or stored unencrypted. Google Drive is the only production provider in this release.

These pages are for developers who build and maintain Unifs. They describe what the code does, not what a user sees. The API reference is rustdoc: signatures, fields and trait methods live there, and these pages link to it. To generate it locally, run `cargo doc --workspace --no-deps`.

## How this book is organized

- [Getting started](getting-started.md) explains build, run, test, configuration and logging.
- [Architecture](architecture.md) describes the layers and the path of a request from the UI to a provider and back.
- [Runtime](runtime.md) covers threads, tasks, channels and cancellation.
- [Data layout](data-layout.md) lists what is stored locally and in each cloud account, including the SQLite schema.
- The [flows](flows/first-launch-and-vault-creation.md) section follows one user action at a time from the UI to the cloud, with the failure paths.
- The [concepts](concepts/unified-drive.md) section explains the ideas the code is built on: the vault, the key hierarchy, the transport, the sync protocol, the message bus, and the rest.
- The [crates](crates/types.md) section has one page per workspace crate, ordered from the lowest layer to the highest. Start with [types](crates/types.md) and follow the dependency flow.
- The [glossary](glossary.md) defines every project term in one or two lines and links to the page that explains it.
- [Open questions](open-questions.md) lists what could not be confirmed from the code.

## Crate map

The workspace is a set of single-purpose crates. `app` is the only crate that wires engines together; `desktop` is the composition root and binary. The dependency rules are checked by `scripts/check-dependency-rules.sh`.

```mermaid
flowchart TB
    subgraph UI["UI layer"]
        UI_GPUI["ui-gpui<br/>GPUI interface"]
        UI_CLI["ui-cli<br/>CLI binary"]
    end
    subgraph Binary["Binary layer"]
        DESKTOP["desktop<br/>Composition root"]
    end
    subgraph Orchestration["Orchestration layer"]
        APP["app<br/>Runtime, command dispatch, vault flows"]
    end
    subgraph Adapter["Adapter layer"]
        OAUTH["oauth-kit"]
        CREDSTORE["credstore"]
        GDRIVE["provider-gdrive"]
        LOCAL["provider-local"]
    end
    subgraph Logic["Logic layer"]
        SYNC["sync"]
        VAULT["vault"]
        DB["db"]
        STORAGE["storage"]
        MEDIA["media"]
        VFS["vfs"]
    end
    subgraph Crypto["Crypto layer"]
        CRYPTO["crypto"]
    end
    subgraph Contract["Contract layer"]
        PROTOCOL["protocol"]
        PROVIDER_API["provider-api"]
    end
    subgraph Base["Base layer"]
        TYPES["types"]
        SUPPORT["support"]
    end

    UI_GPUI -->|protocol| PROTOCOL
    UI_CLI -->|protocol| PROTOCOL
    DESKTOP --> APP
    DESKTOP --> UI_GPUI
    APP --> SYNC
    APP --> VAULT
    APP --> DB
    APP --> STORAGE
    APP --> MEDIA
    APP --> VFS
    APP --> CRYPTO
    APP --> OAUTH
    APP --> CREDSTORE
    APP --> GDRIVE
    APP --> LOCAL
    APP --> PROVIDER_API
    APP --> PROTOCOL
    SYNC --> VAULT
    SYNC --> DB
    SYNC --> STORAGE
    VAULT --> CRYPTO
    DB --> TYPES
    DB --> SUPPORT
    STORAGE --> PROVIDER_API
    STORAGE --> CRYPTO
    STORAGE --> PROTOCOL
    MEDIA --> TYPES
    VFS --> TYPES
    CRYPTO --> TYPES
    CRYPTO --> SUPPORT
    PROTOCOL --> TYPES
    PROTOCOL --> SUPPORT
    PROVIDER_API --> TYPES
    PROVIDER_API --> SUPPORT
    OAUTH --> PROVIDER_API
    OAUTH --> SUPPORT
    OAUTH --> TYPES
    CREDSTORE --> SUPPORT
    CREDSTORE --> TYPES
    GDRIVE --> PROVIDER_API
    GDRIVE --> SUPPORT
    GDRIVE --> TYPES
    GDRIVE --> OAUTH
    LOCAL --> PROVIDER_API
    LOCAL --> CRYPTO
    LOCAL --> SUPPORT
    LOCAL --> TYPES

    classDef base fill:#e1f5e1,stroke:#333;
    classDef contract fill:#e3f2fd,stroke:#333;
    classDef crypto fill:#f3e5f5,stroke:#333;
    classDef logic fill:#fff3e0,stroke:#333;
    classDef adapter fill:#e0f2f1,stroke:#333;
    classDef orchestration fill:#ffebee,stroke:#333;
    classDef ui fill:#fce4ec,stroke:#333;
    classDef binary fill:#eceff1,stroke:#333;

    class TYPES,SUPPORT base;
    class PROTOCOL,PROVIDER_API contract;
    class CRYPTO crypto;
    class SYNC,VAULT,DB,STORAGE,MEDIA,VFS logic;
    class OAUTH,CREDSTORE,GDRIVE,LOCAL adapter;
    class APP orchestration;
    class UI_GPUI,UI_CLI ui;
    class DESKTOP binary;
```

| Layer | Crate | Responsibility |
| --- | --- | --- |
| Base | [types](crates/types.md) | IDs, domain records, vault operations, error kinds. No I/O. |
| Base | [support](crates/support.md) | `Clock`, `Rng`, retry policy, configuration types, error-kind trait. |
| Domain | [vfs](crates/vfs.md) | Pure virtual tree: create, rename, move, delete produce `VaultOp`s. |
| Contract | [protocol](crates/protocol.md) | Command, query, event and DTO types for the UI-to-core bus. |
| Contract | [provider-api](crates/provider-api.md) | `StorageProvider` and `ProviderFactory` traits and provider value types. |
| Crypto | [crypto](crates/crypto.md) | Envelope, key schedule, recovery keys, segmented container, journal formats. |
| Crypto | [vault](crates/vault.md) | Vault snapshot and change-record encoding, replay, compaction planning. |
| State | [db](crates/db.md) | SQLite projection of the vault, journals, search, rebuild. |
| IO | [media](crates/media.md) | MIME detection, metadata probing and thumbnails. |
| IO | [storage](crates/storage.md) | Placement, splitting, upload/download pipelines, verification. |
| Logic | [sync](crates/sync.md) | Revisions, conflict resolution, rebase, envelope selection, polling plans. |
| Adapter | [oauth-kit](crates/oauth-kit.md) | PKCE, state, loopback redirect listener and browser launch. |
| Adapter | [credstore](crates/credstore.md) | Credential storage behind a trait, with an OS keyring backend. |
| Adapter | [provider-gdrive](crates/provider-gdrive.md) | Google Drive implementation and its OAuth flow. |
| Adapter | [provider-local](crates/provider-local.md) | On-disk fake provider with fault injection for tests and dev builds. |
| Support | [testkit](crates/testkit.md) | Provider contract suite, fixtures, fake clock and RNG. Dev-dependency only. |
| Orchestration | [app](crates/app.md) | Runtime, command dispatch, vault flows, sync task, persistence wiring. |
| UI | [ui-gpui](crates/ui-gpui.md) | GPUI interface. Talks to the core only through `protocol`. |
| Binary | [desktop](crates/desktop.md) | Starts the app, passes the `CoreHandle` to the UI (`unifs-desktop`). |
| Binary | `ui-cli` | Command-line interface for the same core (`unifs-cli`, 24 subcommands; supports the `local-provider` feature for dev builds). |
