# Getting started

```mermaid
flowchart TB
    Start(["Start"])
    Prereq["Install Rust 1.97.1<br/>cargo-nextest, cargo-deny, cargo-audit<br/>mdbook, mdbook-mermaid"]
    Build["cargo build --workspace"]
    RunDesktop["cargo run -p desktop<br/>GUI (cloud profile)"]
    RunCLI["cargo run -p ui-cli<br/>CLI (local-provider feature)"]
    Config["Copy config.toml.example<br/>to OS config path"]
    Test["cargo nextest run --workspace"]
    Gate["cargo fmt, clippy, deny, audit"]

    Start --> Prereq
    Prereq --> Build
    Build --> RunDesktop
    Build --> RunCLI
    Build --> Config
    Build --> Test
    Test --> Gate
```

## Prerequisites

- Rust. The workspace pins its toolchain in `rust-toolchain.toml`.
- `cargo-nextest`, `cargo-deny` and `cargo-audit` for the test and gate commands below.
- `mdbook` and `mdbook-mermaid` to build this book.

The workspace builds on Linux, macOS and Windows. On macOS the GPUI-dependent `ui-gpui` and `desktop` crates are excluded from builds because `gpui-pre-macos` uses an unstable std API without a feature gate. The credential store uses the OS keyring on those three platforms and an in-memory store elsewhere.

## Build

```sh
cargo build --workspace
```

## Run

```sh
cargo run -p desktop
```

This is the cloud profile. It reads `config.toml` for the OS, starts the core and opens the window. Without Google Drive credentials the app still starts, but connecting an account reports that Google Drive is not configured (`crates/desktop/src/main.rs`).

### Run the command-line interface

```sh
cargo run -p ui-cli
```

The CLI (`unifs-cli`) drives the same core through the bus protocol. It supports 24 subcommands including `connect-account`, `upload-files`, `download-file`, `create-vault`, `unlock-vault`, `search`, `storage-stats` and `operations`. For development against the local provider, build with the `local-provider` feature:

```sh
cargo run -p ui-cli --features local-provider
```

### Run with the development provider

```sh
cargo run -p desktop --features dev-local-provider
```

The feature swaps the Google Drive factory for `provider-local`, opens the local database flavor, and uses separate configuration and data directories. It is compiled only in debug builds: `crates/desktop/src/main.rs` emits a `compile_error!` if the feature is enabled in a release build.

The dev provider keeps its state in `local-provider/` under the development data directory. It reports a 10 GiB quota and aligns object sizes to 256 KiB. `[local] authorize_delay_ms` delays the fake authorization so the UI's waiting state can be observed; it defaults to `3000` and accepts `0` through `3_600_000` (`crates/app/src/config_file.rs`).

## Configuration

Copy `config.toml.example` to the configuration path and edit it. Every key is optional. An unknown key is ignored. A missing key or an invalid value falls back to the documented default, and an invalid value also produces a warning on stderr.

| Platform | Cloud profile | Development profile |
| --- | --- | --- |
| Linux | `~/.config/unifs/config.toml` | `~/.config/unifs-dev/config.toml` |
| macOS | `~/Library/Application Support/Unifs/config.toml` | `~/Library/Application Support/UnifsDev/config.toml` |
| Windows | `%APPDATA%\Unifs\config.toml` | `%APPDATA%\UnifsDev\config.toml` |

`XDG_CONFIG_HOME` replaces `~/.config` and `XDG_DATA_HOME` replaces `~/.local/share` on Linux when either is set. The path logic is in `crates/desktop/src/profile.rs`.

Google Drive credentials are `gdrive.client_id` and `gdrive.client_secret`. They are a desktop OAuth client identity, not a user account. Never commit them. Real Google accounts are connected manually by a developer; automated tests use the local provider.

The keys and their ranges are listed in [Configuration](concepts/configuration.md).

## Logging

Logs go to stderr. The default level is `warn`; override it with `RUST_LOG`:

```sh
RUST_LOG=info cargo run -p desktop
```

`RUST_LOG=unifs=debug` is not a valid target: the workspace crates log under their own names, for example `app`, `storage` or `provider_gdrive`. Use `RUST_LOG=app=debug,storage=debug` for targeted output.

Secrets are never logged. Do not add logging that prints key material, passwords or credential blobs.

## Data directories

| Platform | Cloud data | Development data |
| --- | --- | --- |
| Linux | `~/.local/share/unifs` | `~/.local/share/unifs-dev` |
| macOS | `~/Library/Application Support/Unifs` | `~/Library/Application Support/UnifsDev` |
| Windows | `%LOCALAPPDATA%\Unifs` | `%LOCALAPPDATA%\UnifsDev` |

Each directory holds `unifs.sqlite` (the local projection and journals) and `cache/` (thumbnails). The development profile adds `local-provider/`. See [Data layout](data-layout.md).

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
- `gpui-kit/test-support` is enabled by `ui-gpui`'s dev-dependencies and needs no flag.

The full gate is format check, clippy, tests, `cargo deny check` and the dependency-rule script. Run `cargo audit` and coverage before merging to `main`. The commands are listed in [Testing approach](concepts/testing.md).

## Documentation

```sh
cargo doc --workspace --no-deps
./docs/update-api.sh
mdbook serve docs --open
```

`update-api.sh` regenerates rustdoc and copies `target/doc` into `docs/src/api`, which is where the book's rustdoc links point. Without that step the chapters still build, but the rustdoc links have no target.

## Next

- [Architecture](architecture.md): layers and request flow.
- [Runtime](runtime.md): threads, tasks and channels.
- [Flows](flows/first-launch-and-vault-creation.md): what happens for each user action.
