# Getting started

```mermaid
flowchart TB
    Start(["Start"])
    Prereq["Install Rust 1.97.1<br/>cargo-nextest, cargo-deny, cargo-audit<br/>mdbook, mdbook-mermaid"]
    Build["cargo build --workspace"]
    RunDaemon["cargo run -p daemon<br/>unifsd"]
    RunCLI["cargo run -p ui-cli<br/>unifs-cli"]
    RunUI["cargo run -p ui-nsh<br/>unifs-ui"]
    Config["Copy config.toml.example<br/>to OS config path"]
    Test["cargo nextest run --workspace"]
    Gate["cargo fmt, clippy, deny, audit"]

    Start --> Prereq
    Prereq --> Build
    Build --> RunDaemon
    Build --> RunCLI
    Build --> RunUI
    Build --> Config
    Build --> Test
    Test --> Gate
```

## Prerequisites

- Rust. The workspace pins its toolchain in `rust-toolchain.toml`.
- `cargo-nextest`, `cargo-deny` and `cargo-audit` for the test and gate commands below.
- `mdbook` and `mdbook-mermaid` to build this book.

The workspace builds on Linux and macOS. The credential store uses the OS keyring on those platforms.

## Build

```sh
cargo build --workspace
```

## Run

```sh
cargo run -p daemon
```

This starts `unifsd`, which reads `config.toml` for the OS and owns the core. Without Google Drive credentials the daemon still starts, but connecting an account fails with `app.config.gdrive_missing` (Google Drive is not configured).

`unifsd` accepts `--socket` (`UNIFS_SOCKET`), `--data-dir` (`UNIFS_DATA_DIR`) and `--ws-listen` (`UNIFS_WS_LISTEN`) to override the Unix socket path, the data directory and an optional TCP listen address (`crates/daemon/src/main.rs`).

### Run the command-line interface

```sh
cargo run -p ui-cli
```

The CLI (`unifs-cli`) connects to a running daemon over IPC. It accepts a global `--socket` (`UNIFS_SOCKET`) for a non-default daemon socket, and supports 30 subcommands, including `connect-account`, `upload-files`, `download-file`, `create-vault`, `unlock-vault`, `search`, `storage-stats` and `operations`. For development against the local provider, `provider-local` is a dev-dependency of `ui-cli`; its command tests build an in-process daemon with it, and there is no Cargo feature to enable.

### Run the desktop client

```sh
cargo run -p ui-nsh
```

`unifs-ui` is the native desktop client on Linux and macOS. It connects to the default Unix socket (`ipc::default_socket_path`) and has no `--socket` flag, so it reaches the same daemon as the CLI only when the CLI uses the default too. Start `unifsd` first. The Unifs palette is `crates/ui-nsh/src/ui/theme.json`; the binary applies it on the window at startup.

The local provider keeps its state in `local-provider/` under the daemon's data directory. It reports a 10 GiB quota and aligns object sizes to 256 KiB. `[local] authorize_delay_ms` delays the fake authorization; it defaults to `3000` and accepts `0` through `3_600_000` (`crates/app/src/config_file.rs`).

```mermaid
flowchart LR
    CFG["config.toml"] --> D["unifsd"]
    FLAGS["--socket, --data-dir,<br/>--ws-listen"] --> D
    D --> S["IPC socket<br/>Unix socket, optional TCP"]
    C["unifs-cli<br/>global --socket"] --> S
    U["unifs-ui<br/>default socket only"] --> S
```

## Configuration

Copy `config.toml.example` to the configuration path and edit it. Every key is optional. An unknown key is ignored. A missing key or an invalid value falls back to the documented default, and an invalid value also produces a warning on stderr.

| Platform | Configuration path |
| --- | --- |
| Linux and other non-Windows, non-macOS | `$XDG_CONFIG_HOME/unifs/config.toml`, else `~/.config/unifs/config.toml` |
| macOS | `~/Library/Application Support/Unifs/config.toml` |

`XDG_CONFIG_HOME` replaces `~/.config` and `XDG_DATA_HOME` replaces `~/.local/share` on Linux when either is set. The path logic is in `crates/app/src/config_file.rs`. A build with `dev-local-provider` reads the same file; there is no separate development profile or `unifs-dev` directory.

```mermaid
flowchart LR
    ENV["XDG_CONFIG_HOME or HOME"]
    PATH["config.toml path"]
    LOAD["app::load_config_from"]
    CFG["AppConfig"]
    GD["Option&lt;GDriveConfig&gt;"]
    LOCAL["local.authorize_delay_ms"]
    WARN["warnings on stderr"]

    ENV --> PATH --> LOAD
    LOAD --> CFG
    LOAD --> GD
    LOAD --> LOCAL
    LOAD --> WARN
```

Google Drive credentials are `gdrive.client_id` and `gdrive.client_secret`. They are a desktop OAuth client identity, not a user account. Never commit them. Real Google accounts are connected manually by a developer; automated tests use the local provider.

The keys and their ranges are listed in [Configuration](concepts/configuration.md).

## Logging

Logs go to stderr. The default level is `info`; override it with `RUST_LOG`:

```sh
RUST_LOG=info cargo run -p daemon
```

`RUST_LOG=unifs=debug` is not a valid target: the workspace crates log under their own names, for example `app`, `storage` or `provider_gdrive`. Use `RUST_LOG=app=debug,storage=debug` for targeted output.

Secrets are never logged. Do not add logging that prints key material, passwords or credential blobs.

## Data directories

| Platform | Data directory |
| --- | --- |
| Linux and other non-Windows, non-macOS | `$XDG_DATA_HOME/unifs`, else `~/.local/share/unifs` |
| macOS | `~/Library/Application Support/Unifs` |

When the platform root is unavailable the path falls back to the relative name `unifs`. Each directory holds `unifs.sqlite` (the local projection and journals) and `cache/` (thumbnails). A `dev-local-provider` build adds `local-provider/` to the same directory. See [Data layout](data-layout.md).

```mermaid
flowchart TB
    DATA["data directory"]
    DB["unifs.sqlite<br/>projection, journals, reservations, markers"]
    CACHE["cache/thumbs<br/>thumbnail files"]
    LP["local-provider/<br/>dev-local-provider builds only"]
    DATA --> DB
    DATA --> CACHE
    DATA --> LP
```

## Test

```sh
cargo nextest run --workspace --all-targets
```

One crate:

```sh
cargo nextest run -p vault
```

Some tests need a feature:

- `support/test-util` for the fake clock and RNG tests.
- `testkit/test-util` for the fixed and failing RNG tests.
- `ui-cli` command tests stand up an in-process daemon using `provider-local`, which is a dev-dependency rather than a Cargo feature.
- `ui-nsh` unit tests plus `crates/ui-nsh/tests/daemon_ipc.rs` connect a client to an in-process daemon.

The CI gate is format, clippy and tests per crate group, `cargo deny check` with `cargo audit`, a coverage run and the dependency-rule script (`.github/workflows/ci.yml`). `make ci` runs the format check and the per-crate clippy and test jobs locally; `make check-security` runs deny and audit. The commands are listed in [Testing approach](concepts/testing.md).

```mermaid
flowchart LR
    FMT["fmt"] --> CLIP["clippy<br/>per crate group"]
    CLIP --> TEST["nextest<br/>per crate group"]
    TEST --> SEC["cargo deny check<br/>+ cargo audit"]
    SEC --> COV["coverage"]
    COV --> RULES["check-dependency-rules.sh"]
```

## Documentation

```sh
cargo doc --workspace --no-deps
./docs/update-api.sh
mdbook serve docs --open
```

`update-api.sh` regenerates rustdoc and copies `target/doc` into `docs/src/api`, which is where the book's rustdoc links point. Without that step the chapters still build, but the rustdoc links have no target.

```mermaid
flowchart LR
    DOC["cargo doc --workspace --no-deps"] --> TARGET["target/doc"]
    TARGET --> UPD["./docs/update-api.sh"]
    UPD --> API["docs/src/api"]
    API --> BOOK["mdbook serve docs"]
    BOOK --> OK["rustdoc links resolve"]
    BOOK -.->|"without the update step"| BROKEN["links have no target"]
```

## Next

- [Architecture](architecture.md): layers and request flow.
- [Runtime](runtime.md): threads, tasks and channels.
- [Flows](flows/first-launch-and-vault-creation.md): what happens for each user action.
