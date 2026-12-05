# Configuration

## What it is

Unifs has two configuration layers. The startup layer is `AppConfig`: 20 tuning keys read once from `config.toml` when the process starts. The persisted layer is `types::StorageConfig`: vault metadata stored with the vault itself, holding the vault format version, the default encryption mode and a segment size. The same file also carries an optional Google Drive OAuth client identity and one development-only delay.

## Why the project uses it

Tunables such as piece size, retry backoff, sync interval and Argon2 cost must change without a rebuild. Their bounds must be enforced once, not in every engine, and the defaults must be documented in one place. The vault also needs settings that travel with the data rather than with one machine, which is why `StorageConfig` is persisted and `AppConfig` is not. A bad value must not stop the application: the file loader keeps the default for that key, records a warning and starts.

## How it works in Unifs

### File location

`desktop` chooses a profile first. The cloud profile is used in normal builds; `LocalDevelopment` is used when the `dev-local-provider` feature is enabled. The two profiles use separate directories so a development vault never mixes with a real one.

| Platform | Cloud config | Cloud data | Dev config | Dev data |
| --- | --- | --- | --- | --- |
| Linux | `$XDG_CONFIG_HOME/unifs/config.toml`, else `~/.config/unifs/config.toml` | `$XDG_DATA_HOME/unifs`, else `~/.local/share/unifs` | same roots with `unifs-dev` | same roots with `unifs-dev` |
| macOS | `~/Library/Application Support/Unifs/config.toml` | `~/Library/Application Support/Unifs` | same root with `UnifsDev` | same root with `UnifsDev` |
| Windows | `%APPDATA%\Unifs\config.toml` | `%LOCALAPPDATA%\Unifs`, else `%APPDATA%\Unifs` | same root with `UnifsDev` | same root with `UnifsDev` |

If the platform root variable is missing, the data directory falls back to `<temp>/unifs` or `<temp>/unifs-dev`, and the config directory falls back to the relative names `unifs` or `unifs-dev`. `app::config_path()` implements the cloud path; a test pins it equal to `RuntimeProfile::Cloud.config_path()`.

The data directory holds `unifs.sqlite` and `cache/`. `desktop` creates it before building the app and passes both paths to the builder.

### Loading a file

`app::load_config_from` returns a `LoadedConfig` with the parsed `AppConfig`, an optional `GDriveConfig`, the local authorize delay and a list of warnings.

1. Read the file. A missing file returns the defaults and no warnings. Any other read error returns the defaults and the warning `config.read_failed`.
2. Parse it as TOML. A parse error returns the defaults and the warning `support.config.parse`.
3. Flatten every table into dotted keys such as `sync.poll_interval`.
4. Walk the known-key list. For each present key, convert the TOML integer to the declared type. A wrong type produces `support.config.invalid_type`; the key is skipped.
5. Probe the accepted values with `build_config`. A range failure produces the error code from `build_config` (`support.config.out_of_range`); the key is skipped and the default remains. A relation failure is kept for the cross-key step.
6. Apply the cross-key rule. If `transport.backoff_base > transport.backoff_cap`, both keys are dropped and one `support.config.relation_violation` warning is recorded.
7. Build the final `AppConfig`. If that unexpectedly fails, the whole configuration falls back to `AppConfig::defaults()` with a warning.
8. Read the optional `[gdrive]` and `[local]` sections separately.

A warning renders as `<path>: <code> for <key>`, or `<path>: <code>` when no key applies. `desktop` writes each warning to stderr through `tracing::warn!` and continues.

The diagram shows the load path from the file to `AppConfig`, including the per-key fallback that turns a rejected value into a warning.

```mermaid
flowchart TB
    PROFILE["RuntimeProfile::config_path"]
    FILE["config.toml"]
    READ["load_config_from"]
    TOML["toml::from_str"]
    FLAT["flatten to dotted keys"]
    KEYS["known-key list"]
    FIELD["FIELDS table: type, default, range"]
    BUILD["build_config"]
    APP["AppConfig"]
    WARN["ConfigWarning on stderr"]
    DEFAULTS["AppConfig::defaults"]

    PROFILE --> FILE
    FILE --> READ
    READ --> TOML
    TOML --> FLAT
    FLAT --> KEYS
    KEYS --> BUILD
    FIELD --> BUILD
    KEYS -->|"support.config.invalid_type"| WARN
    BUILD -->|"support.config.out_of_range"| WARN
    BUILD -->|"support.config.relation_violation"| WARN
    BUILD -->|valid| APP
    WARN -->|"rejected keys keep defaults"| APP
    TOML -->|parse error| DEFAULTS
    FLAT -.->|"unknown keys are not read"| APP
```

### Configuration keys

Every key is optional. The type, default, range and setter live in one table in `crates/support/src/config/fields.rs`.

| Key | Type | Default | Range | Consumed by |
| --- | --- | --- | --- | --- |
| `argon2.memory_kib` | `u32` | 65536 | 19456..=524288 | Argon2 key derivation |
| `argon2.iterations` | `u32` | 3 | 2..=10 | Argon2 key derivation |
| `argon2.parallelism` | `u32` | 4 | 1..=16 | Argon2 key derivation |
| `container.segment_size` | `u32` | 1048576 | 1..=16777216 | Container encoding and object profile |
| `transport.piece_size` | `u32` | 8388608 | 1..=4294967295 | Upload piece size, download chunk, migration |
| `transport.concurrency_per_account` | `u32` | 3 | 1..=64 | None today |
| `transport.max_retries` | `u32` | 5 | 0..=255 | `RetryPolicy` |
| `transport.backoff_base` | `u64` | 500 | 1..=86400000 | `RetryPolicy` |
| `transport.backoff_cap` | `u64` | 60000 | 1..=86400000 | `RetryPolicy` |
| `placement.headroom` | `u64` | 104857600 | 0..=`u64::MAX` | Account capacity planning |
| `sync.poll_interval` | `u64` | 60000 | 1..=86400000 | Sync task and sync flow |
| `orphan.safety_window` | `u64` | 86400000 | 0..=`u64::MAX` | Orphan scan |
| `vault.decode_limit_bytes` | `u64` | 134217728 | 1048576..=17179869184 | Vault decode limit |
| `vault.object_limit_bytes` | `u64` | 268435456 | 1048576..=17179869184 | Vault object size limit |
| `compaction.max_records` | `u32` | 100 | 1..=1000000 | Compaction plan |
| `compaction.max_age` | `u64` | 604800000 | 1..=`u64::MAX` | Compaction plan |
| `compaction.keep_snapshots` | `u32` | 3 | 1..=100 | Compaction plan |
| `compression.zstd_level` | `i32` | 3 | 1..=22 | Container encode options |
| `thumbnail.max_edge` | `u32` | 160 | 1..=4096 | Thumbnail policy |
| `bus.progress_max_rate` | `u32` | 10 | 1..=1000 | Progress events per second |

Units follow the key name: `_ms` values are milliseconds, `_bytes` and `headroom` are bytes, `segment_size` and `piece_size` are bytes, `memory_kib` is KiB, and `max_edge` is pixels. `compaction.max_age` is also milliseconds.

Cross-key rule: `transport.backoff_base <= transport.backoff_cap`.

### Sections outside `AppConfig`

| Section | Fields | Behavior |
| --- | --- | --- |
| `[gdrive]` | `client_id`, `client_secret` | Strings, trimmed. Both must be non-empty. Otherwise `gdrive` is `None` and the app starts without Google Drive. |
| `[local]` | `authorize_delay_ms` | Integer from 0 to 3,600,000, default 3,000. Used only by the `dev-local-provider` build; parsed and validated in normal builds but unused. |

A missing Google Drive identity is not an error at startup. `desktop` logs a warning, and a later `ConnectAccount` fails with `app.config.gdrive_missing`. An empty or partial `[gdrive]` pair likewise yields no identity.

### Builder-only settings

These are not configuration keys. `desktop` or a test passes them directly to `UnifsAppBuilder`.

| Setting | Default | Rule |
| --- | --- | --- |
| Command channel capacity | 64 | Zero is rejected with `app.config.bus` |
| Query channel capacity | 64 | Zero is rejected with `app.config.bus` |
| Event broadcast capacity | 256 | Zero is rejected with `app.config.bus`; overflow is enabled |
| Database path | none, in memory | `Some(path)` opens a file; `with_local_database(true)` selects the local flavor |
| Cache directory | `<temp>/unifs-cache` | `desktop` overrides it with `<data>/cache` |
| Password at launch | false | Restores an unlocked session only when false |

### Persisted vault configuration

`types::StorageConfig` is different from `AppConfig`. It is serialized into the vault snapshot and into the local SQLite projection.

| Field | Type | Default at vault creation | Validation |
| --- | --- | --- | --- |
| `vault_format_version` | `VaultFormatVersion` | 1 | Accepted versions only |
| `encryption_default` | `EncryptionMode` | Chosen by the user at creation | Enum value |
| `container_segment_size_bytes` | `u32` | 1,048,576 | 1..=16,777,216 |

Changes travel as `VaultOp::ConfigChanged` with a `StorageConfigPatch`. The UI currently changes only `encryption_default` through `SetEncryptionDefault`; format-version and segment-size patches arrive from sync or tests.

## Where it lives in the code

| Area | Path | Related page |
| --- | --- | --- |
| Key table, defaults, ranges, setters | `crates/support/src/config/` | [support](../crates/support.md) |
| TOML loading, warnings, gdrive and local sections | `crates/app/src/config_file.rs` | [app](../crates/app.md) |
| Builder settings and bus capacities | `crates/app/src/builder/mod.rs` | [app](../crates/app.md) |
| Profile directories | `crates/desktop/src/profile.rs` | [desktop](../crates/desktop.md) |
| Startup path selection and warning logging | `crates/desktop/src/main.rs` | [desktop](../crates/desktop.md) |
| Example file | `config.toml.example` | — |
| Google Drive client identity | `crates/provider-gdrive/src/config.rs` | [provider-gdrive](../crates/provider-gdrive.md) |
| Persisted vault configuration | `crates/types/src/config.rs` | [types](../crates/types.md) |

Key rustdoc entries: [AppConfig](../api/support/struct.AppConfig.html), [build_config](../api/support/fn.build_config.html), [ConfigValue](../api/support/enum.ConfigValue.html), [argon2_bounds](../api/support/fn.argon2_bounds.html), [LoadedConfig](../api/app/struct.LoadedConfig.html), [ConfigWarning](../api/app/struct.ConfigWarning.html), [load_config_from](../api/app/fn.load_config_from.html), [config_path](../api/app/fn.config_path.html), [UnifsAppBuilder](../api/app/struct.UnifsAppBuilder.html), [RuntimeProfile](../api/unifs_desktop/profile/enum.RuntimeProfile.html), [data_dir_from_root](../api/unifs_desktop/profile/fn.data_dir_from_root.html), [GDriveConfig](../api/provider_gdrive/struct.GDriveConfig.html), [StorageConfig](../api/types/config/struct.StorageConfig.html), [RetryPolicy](../api/support/struct.RetryPolicy.html).

## Rules and invariants

- Every key is optional. A missing file, missing key or invalid value leaves the documented default in place.
- One table defines each key's name, type, default, range and setter. `AppConfig` fields are private, so every value that escapes the crate has passed the same checks.
- A value accepted into `AppConfig` is inside its range, and `transport.backoff_base <= transport.backoff_cap`.
- Unknown keys and unknown tables are ignored without a warning.
- Invalid file values are warnings, not startup failures. The library constructor `build_config` still returns typed errors; the warning behavior belongs to the file loader.
- Configuration is loaded once at startup. Commands cannot change it.
- Secrets are never logged. `GDriveConfig` redacts `client_secret` in `Debug`, and configuration warnings carry only a path, a code and a key.
- The `[local]` timing is dev-only. A release build parses it but never uses it.
- `StorageConfig` is vault metadata, not a machine setting. It is persisted, validated and changed through vault operations.

## Limitations and trade-offs

- There is no runtime reload and no configuration command. A changed file takes effect on the next start.
- Warnings are written to stderr only. The UI does not display them, so a user who starts the desktop from a launcher may not see a rejected key.
- Unknown keys and typos are silent. `sync.pollinterval` is ignored and the default interval stays in effect.
- A backoff relation failure discards both supplied values, not just the larger one. A user who sets only `transport.backoff_base` above the default cap loses that value and gets the default base and cap.
- `gdrive.client_secret` is stored as plaintext in `config.toml`. There is no secret manager for the OAuth client identity. The example file warns never to commit real credentials.
- `transport.concurrency_per_account` is parsed, range-checked and exposed by `AppConfig::transport_concurrency_per_account`, but no production code reads it (`crates/support/src/config/fields.rs:141-154`, `crates/support/src/config/mod.rs:121-124`). The current transport code has no concurrency limiter.
- The persisted `container_segment_size_bytes` is not the value used to encode containers. Encoding reads `AppConfig::container_segment_size` (`crates/app/src/commit.rs:29`), and no code reads the persisted field for encoding, so the two can disagree.
- Defaults exist twice: in `AppConfig::defaults` and in the `FIELDS` table. A fixture test compares 20 keys and catches drift, but a new key must be added in both places.
- `AppConfig` derives `Serialize` over its private flat fields while `Deserialize` expects nested tables through `AppConfigWire`. Serializing and deserializing the same value does not round-trip the keys.
- The local authorize delay has a fixed one-hour maximum and no configuration-key entry in `AppConfig`; it is parsed separately in `config_file`.
- `app::config_path` and `RuntimeProfile` use separate path code. A test pins the cloud paths equal, but the two implementations can drift for a new platform.
