# ui-cli

## Purpose

`ui-cli` is the command-line client for Unifs. It talks to a running `unifsd` daemon over IPC using the same bus protocol as the core, offering 30 subcommands for account management, vault operations, file transfers, search and settings.

It holds no domain logic. Every command submits a `protocol::Command` through `CoreHandle::submit`, waits on the per-request event stream, and prints the terminal event or the mapped error.

The package is named `ui-cli`; the binary is `unifs-cli` (`crates/ui-cli/Cargo.toml`).

```mermaid
flowchart TD
    CLI["unifs-cli: 30 subcommands"] --> ACCT["account management<br/>Accounts, ConnectAccount, DisconnectAccount, RemoveAccount"]
    CLI --> VAULT["vault operations<br/>CreateVault, UnlockVault, ChangePassword, recovery keys, rotation"]
    CLI --> FILES["files and nodes<br/>UploadFiles, DownloadFile, Folder, File, Rename, Move, Delete"]
    CLI --> MISC["search, settings, operations and completions<br/>Search, Settings, StorageStats, Operations, Completions"]
```

## Position in the workspace

`ui-cli` depends on:

- [`ipc`](ipc.md), which supplies the daemon client.
- [`protocol`](protocol.md), which supplies `Command`, `Query`, `CoreHandle`, `CommandHandle`, `QueryHandle`, `RequestEvent`, `QueryReply` and `ErrorDto`.
- [`types`](types.md), which supplies `ProviderId`, `AccountId`, `EncryptionMode`, `NodeId` and `RequestId`.
- `tokio`, `clap` (with `env`), `clap_complete` and `uuid`.

Dev-dependencies include [`app`](app.md), `provider-api`, `provider-local` and `tracing`; the in-process daemon tests use them. Nothing depends on `ui-cli`; it is a workspace binary.

```mermaid
flowchart LR
    IPC["ipc"] --> CLI["ui-cli"]
    PROTOCOL["protocol"] --> CLI
    TYPES["types"] --> CLI
    EXT["tokio, clap, clap_complete, uuid"] --> CLI
    DEV["app, provider-api, provider-local, tracing<br/>dev-dependencies"] --> CLI
    CLI -.->|"nothing depends on it"| BIN["workspace binary"]
```

## Main types and traits

| Name | Rustdoc link | Role |
| --- | --- | --- |
| `main` | — | Entry point: parses clap args, handles completions, dispatches to `commands::run_cli`. |
| `Cli` | — | Top-level clap parser with a global `--socket` (env `UNIFS_SOCKET`) and the optional subcommand. |
| `Commands` | — | 30-subcommand enum: `SessionState`, `Accounts`, `Folder`, `File`, `Search`, `StorageStats`, `Operations`, `RecoveryStatus`, `Settings`, `ConnectAccount`, `DisconnectAccount`, `RemoveAccount`, `CreateVault`, `UnlockVault`, `ChangePassword`, `UnlockWithRecoveryKey`, `RegenerateRecoveryKeys`, `ConfirmRecoveryKeys`, `AcknowledgeRecoveryKeys`, `RotateVaultKey`, `SetEncryptionDefault`, `UploadFiles`, `DownloadFile`, `CreateFolder`, `Rename`, `Move`, `ResolvePath`, `Delete`, `CancelOperation`, `Completions`. |
| `run_cli` | — | Connects to the daemon and dispatches each subcommand to its handler in `crates/ui-cli/src/commands/`. |

Each command handler lives in its own file under `crates/ui-cli/src/commands/`: `accounts.rs`, `acknowledge_recovery_keys.rs`, `cancel_operation.rs`, `change_password.rs`, `confirm_recovery_keys.rs`, `connect_account.rs`, `create_folder.rs`, `create_vault.rs`, `delete.rs`, `disconnect_account.rs`, `download_file.rs`, `file.rs`, `folder.rs`, `move_cmd.rs`, `operations.rs`, `recovery_status.rs`, `regenerate_recovery_keys.rs`, `remove_account.rs`, `rename.rs`, `resolve.rs`, `rotate_vault_key.rs`, `search.rs`, `session_state.rs`, `set_encryption_default.rs`, `settings.rs`, `storage_stats.rs`, `unlock_vault.rs`, `unlock_with_recovery_key.rs`, `upload_files.rs`.

Shared backend helpers live in `crates/ui-cli/src/backend.rs` (command submission and query wrappers) and `crates/ui-cli/src/completions.rs` (shell completion generation). `backend.rs` defines the waits: 60 seconds for ordinary commands, 320 seconds for `ConnectAccount` and 300 seconds for `CreateVault`; `commands::require_unlocked_vault` checks session state with a 10-second limit before vault commands.

```mermaid
classDiagram
    class Cli {
      socket: Option
    }
    class Commands {
      <<enumeration>>
      subcommands: 30
    }
    class run_cli {
      +connect()
      +dispatch()
    }
    class backend {
      +submit_command()
      +query()
      +waits: 60 s, 320 s, 300 s
    }
    class require_unlocked_vault {
      +checks session within 10 s
    }
    Cli --> Commands
    run_cli --> Commands
    run_cli --> backend
    Commands --> require_unlocked_vault
```

## How it works

```mermaid
flowchart TB
    User[("User")]
    CLI["unifs-cli<br/>clap subcommand"]
    Backend["backend.rs<br/>submit and query wrappers"]
    Client["CoreHandle from ipc::Client<br/>WebSocket bridge"]
    Daemon["unifsd<br/>dispatch + core worker"]
    Events["CommandHandle<br/>RequestEvent stream"]
    Output["stdout/stderr<br/>result or error"]

    User -->|subcommand| CLI
    CLI -->|"CommandEnvelope with a new RequestId"| Backend
    Backend -->|CoreHandle::submit| Client
    Client -->|"JSON frames over the Unix socket"| Daemon
    Daemon -->|"Accepted, Progress, Completed/Failed"| Events
    Events --> Output
```

1. `main` parses `Cli` with clap. `Completions` is handled before connecting; running with no subcommand prints usage and exits with code 2.
2. `commands::run_cli` starts a tokio runtime, connects to the daemon socket with `ipc::Client::connect`, takes its `CoreHandle`, and matches on the subcommand.
3. Each handler submits a `CommandEnvelope` (a fresh `RequestId` per invocation) through `CoreHandle::submit`, receives a `CommandHandle`, polls `RequestEvent` values on its unbounded stream, and prints progress and the terminal `Completed`/`Failed`. Query handlers use `QueryHandle::try_receive` in a loop.
4. Failures arrive as `ErrorDto` with a stable code and kind; the CLI prints them as `unifs: {error}` and exits 1.

## Configuration and features

No Cargo features. The only global option is `--socket` (env `UNIFS_SOCKET`), defaulting to `ipc::default_socket_path()`. Configuration and data directories belong to the daemon (see [Configuration](../concepts/configuration.md)).

```mermaid
flowchart LR
    OPT["--socket / UNIFS_SOCKET"] --> DEFAULT["ipc::default_socket_path when unset"]
    DEFAULT --> CONN["ipc::Client::connect"]
    CFG["config.toml"] -.->|"owned by the daemon, not the CLI"| DAEMON["unifsd"]
```

## Testing

- `crates/ui-cli/src/commands/tests/` covers command handlers against an in-process daemon core (`harness::build_core_local_for_test`).
- `crates/ui-cli/src/commands/daemon_ipc_tests.rs` stands up a real `ipc::Server` and drives it through `ipc::Client`, including a connect-account round trip.
- `crates/ui-cli/src/cli/tests.rs` covers argument parsing.
- Run: `cargo nextest run -p ui-cli`

```mermaid
flowchart TD
    T["cargo nextest run -p ui-cli"] --> H["commands/tests/<br/>handlers against an in-process core"]
    T --> D["daemon_ipc_tests.rs<br/>real ipc::Server through ipc::Client"]
    T --> C["cli/tests.rs<br/>argument parsing"]
    H --> HAR["harness::build_core_local_for_test"]
    D --> RT["connect-account round trip"]
```

## Gotchas

- **CLI is a client.** Production `unifs-cli` connects to `unifsd`; it does not own the core runtime.
- **Local provider is test-only.** The local provider is available to tests through dev-dependencies; production runs connect to the daemon's configured factory.
- **Every subcommand is a separate bus request.** Each one gets its own `RequestId`, its own event stream, and its own terminal event. There is no batching across subcommands.
- **ConnectAccount runs the OAuth loop synchronously** inside the daemon's command worker, so it can occupy the worker for the full consent timeout (320 seconds in the CLI) while other commands wait behind it (see [Runtime](../runtime.md)).
- **Shell completions are handled before connecting.** `Completions { shell }` does not need a `CoreHandle` or configuration; it generates completions and exits immediately with code 0. Unsupported shells exit 1.
- **Vault commands pre-check the session.** `require_unlocked_vault` queries `GetSessionState` and returns a hint to connect an account, create a vault or unlock it before the command runs.

```mermaid
flowchart LR
    A["CLI is a client"] --> A1["no core runtime in the CLI"]
    B["one RequestId per subcommand"] --> B1["no batching, one terminal event each"]
    C["ConnectAccount OAuth loop"] --> C1["worker busy up to 320 s"]
    D["Completions subcommand"] --> D1["handled before connecting"]
    E["vault command"] --> E1["require_unlocked_vault hint first"]
```
