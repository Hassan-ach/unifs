# Unifs

[![CI](https://github.com/Hassan-ach/unifs/actions/workflows/ci.yml/badge.svg)](https://github.com/Hassan-ach/unifs/actions/workflows/ci.yml)

Unifs is a Rust desktop application that presents several cloud storage accounts as one virtual drive. File metadata lives in a single encrypted vault stored in the user's own cloud accounts, and file contents can be encrypted per file or stored unencrypted. Google Drive is the only production provider in this release.

The UI is built with [GPUI](https://github.com/zed-industries/zed) through `gpui-kit`; the core is a set of single-purpose crates connected by a typed message bus.

## Status

Early development, pre-release. The first full implementation exists but has not yet been verified end to end against real accounts. Manual testing and hardening are ongoing toward a first working release. Active issues and limitations are tracked in [KNOWN_ISSUES.md](KNOWN_ISSUES.md).

## How it works

- **Private vault metadata** - the drive tree, file records and account metadata are encoded into vault snapshots and change records, encrypted, and stored in the connected cloud accounts themselves.
- **Optional per-file encryption** - file content is wrapped in a segmented container when encryption is enabled; plain files are uploaded as-is.
- **Multi-account placement** - storage is spread across accounts with configurable headroom, and operations are journaled so interrupted uploads, downloads and deletes can be resumed or rolled back.
- **Local projection** - a SQLite database mirrors the vault for search and fast queries; it is rebuilt from the vault when needed.
- **Sync** - revisions, conflict resolution and rebase keep several devices and accounts consistent.
- **Ports and adapters** - time, randomness, network, filesystem, credential store and dialogs are injected; decision logic stays pure and testable.

## Workspace layout

A Cargo workspace of small crates. `app` wires the engines together, `desktop` is the composition root and binary, and `ui-gpui` talks to the core only through `protocol`.

| Layer | Crate | Responsibility |
| --- | --- | --- |
| Base | `types` | IDs, domain records, vault operations, error kinds |
| Base | `support` | Clock, RNG, retry policy, configuration types |
| Domain | `vfs` | Pure virtual tree; mutations produce vault operations |
| Contract | `protocol` | Command, query, event and DTO types for the UI-to-core bus |
| Contract | `provider-api` | `StorageProvider` / `ProviderFactory` traits and provider types |
| Crypto | `crypto` | Envelope, key schedule, recovery keys, segmented container |
| Crypto | `vault` | Vault encoding, replay, compaction planning |
| State | `db` | SQLite projection of the vault, journals, search, rebuild |
| IO | `media` | MIME detection, metadata probing, thumbnails |
| IO | `storage` | Placement, splitting, upload/download pipelines, verification |
| Logic | `sync` | Revisions, conflict resolution, rebase, polling plans |
| Adapter | `oauth-kit` | PKCE, state, loopback redirect listener, browser launch |
| Adapter | `credstore` | Credential storage behind a trait, with an OS keyring backend |
| Adapter | `provider-gdrive` | Google Drive implementation and OAuth flow |
| Adapter | `provider-local` | On-disk fake provider with fault injection for tests and dev |
| Support | `testkit` | Provider contract suite, fixtures, fake clock and RNG |
| Orchestration | `app` | Runtime, command dispatch, vault flows, sync task, wiring |
| UI | `ui-gpui` | GPUI interface, bus client only |
| Binary | `desktop` | Starts the app and hands the core handle to the GUI (`unifs-desktop`) |
| Binary | `ui-cli` | Command-line interface for the same core (`unifs-cli`, 24 subcommands) |

Crate dependency rules are enforced by `scripts/check-dependency-rules.sh`.

## Getting started

### Prerequisites

- Rust - the toolchain is pinned in `rust-toolchain.toml` (1.97.1).
- `cargo-nextest`, `cargo-deny` and `cargo-audit` for the test and gate commands.
- `mdbook` and `mdbook-mermaid` to build the developer book.

The workspace builds on Linux, macOS and Windows; on macOS the GPUI-dependent `ui-gpui` and `desktop` crates are excluded from CI builds.

### Build and run

```sh
cargo build --workspace
cargo run -p desktop          # GUI (unifs-desktop)
cargo run -p daemon           # Core daemon (unifsd)
cargo run -p ui-cli           # CLI (unifs-cli)
```

Without Google Drive credentials the app still starts, but connecting an account reports that Google Drive is not configured.

`unifs-cli` does not embed the core: it connects to a running `unifsd` over IPC (WebSocket + TLS) and sends the same bus commands as the GUI (`connect-account`, `upload-files`, `download-file`, `create-vault`, `unlock-vault`, etc.). Start `unifsd` first, then point the CLI at it:

- `--daemon-addr <HOST:PORT>` — listen address (default `127.0.0.1:8765`)
- `--daemon-token <TOKEN>` — auth token, or set `UNIFS_DAEMON_TOKEN` when the flag is omitted

Global `--config` and `--data-dir` are accepted for compatibility but apply to the daemon, not the CLI process. Integration tests can enable the `local-provider` feature on `ui-cli` to exercise commands against an in-process test daemon with `provider-local`.

### Run with the development provider

```sh
cargo run -p desktop --features dev-local-provider
```

This swaps Google Drive for `provider-local`, uses separate configuration and data directories, and is only compiled in debug builds. It reports a 10 GiB quota and keeps its state under `local-provider/` in the development data directory.

## Configuration

Copy [config.toml.example](config.toml.example) to the OS configuration path and edit it. Every key is optional; invalid values fall back to the documented default with a warning on stderr.

| Platform | Configuration |
| --- | --- |
| Linux | `~/.config/unifs/config.toml` |
| macOS | `~/Library/Application Support/Unifs/config.toml` |
| Windows | `%APPDATA%\Unifs\config.toml` |

Google Drive credentials are `gdrive.client_id` and `gdrive.client_secret` - a desktop OAuth client identity, not a user account. Never commit real credentials.

Logs go to stderr; the default level is `warn`, override it with `RUST_LOG`:

```sh
RUST_LOG=info cargo run -p desktop
```

## Testing and quality gate

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run --workspace --all-targets
cargo deny check
bash scripts/check-dependency-rules.sh
```

`cargo audit` and `cargo llvm-cov --workspace --all-targets` are run before merging into `main`. CI runs on Linux, macOS and Windows (see `.github/workflows/ci.yml`); on macOS the GPUI-dependent `ui-gpui` and `desktop` crates are excluded because `gpui-pre-macos` uses an unstable std API without a feature gate. The `fuzz/` directory holds fuzzing targets excluded from the workspace.

## Documentation

- Developer book (mdBook): `mdbook serve docs --open` - architecture, runtime, data layout, per-crate pages, flows and concepts.
- API reference (rustdoc): `cargo doc --workspace --no-deps`.
- [AGENTS.md](AGENTS.md) - repository working rules and conventions.
- [KNOWN_ISSUES.md](KNOWN_ISSUES.md) - active issues and accepted limitations.

## License

Licensed under either of [MIT](https://opensource.org/licenses/MIT) or [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0), at your option.
