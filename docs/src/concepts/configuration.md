# Configuration

## What it is

Unifs has two configuration layers. The startup layer is `AppConfig`: 20 tuning keys read once from `config.toml` when the process starts. The persisted layer is `types::StorageConfig`: vault metadata stored with the vault itself, holding the vault format version, the default encryption mode and a segment size. The same file also carries an optional Google Drive OAuth client identity and one development-only delay.

```mermaid
flowchart LR
    START["process start"] --> APPCONFIG["AppConfig: 20 tuning keys from config.toml"]
    VAULT["vault metadata"] --> STORAGECONFIG["StorageConfig: format version, encryption default, segment size"]
    FILE["config.toml"] --> GDRIVE["optional gdrive identity"]
    FILE --> LOCAL["optional local authorize delay"]
```

## Why the project uses it

Tunables such as piece size, retry backoff, sync interval and Argon2 cost must change without a rebuild. Their bounds must be enforced once, not in every engine, and the defaults must be documented in one place. The vault also needs settings that travel with the data rather than with one machine, which is why `StorageConfig` is persisted and `AppConfig` is not. A bad value must not stop the application: the file loader keeps the default for that key, records a warning and starts.

```mermaid
flowchart LR
    BAD["bad config value"] --> KEEP["keep the default for that key"]
    KEEP --> WARN["record a warning"]
    WARN --> START["start normally"]
```

## How it works in Unifs

### File location

`app::config_path` and `app::data_dir` choose the directories. Both functions live in `crates/app/src/config_file.rs`, and a `dev-local-provider` build uses the same paths as a production build.

| Platform | Config | Data |
| --- | --- | --- |
| Linux | `$XDG_CONFIG_HOME/unifs/config.toml`, else `~/.config/unifs/config.toml` | `$XDG_DATA_HOME/unifs`, else `~/.local/share/unifs` |
| macOS | `~/Library/Application Support/Unifs/config.toml` | `~/Library/Application Support/Unifs` |

If the platform root variable is missing, both functions fall back to the relative directory `unifs`.

```mermaid
flowchart TD
    A["config_path or data_dir"] --> B{"platform"}
    B -- Linux --> C{"XDG or HOME set?"}
    C -- yes --> F["join unifs"]
    C -- no --> G["relative unifs"]
    B -- macOS --> E["HOME/Library/Application Support/Unifs"]
    E --> F
```

The data directory holds `unifs.sqlite`, `cache/`, and, in a `dev-local-provider` build, the local provider's `local-provider/` state directory. `bootstrap_daemon` creates it before building the app and passes the database and cache paths to the builder.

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

A warning renders as `<path>: <code> for <key>`, or `<path>: <code>` when no key applies. `daemon` writes each warning to stderr through `tracing::warn!` and continues.

The diagram shows the load path from the file to `AppConfig`, including the per-key fallback that turns a rejected value into a warning.

```mermaid
flowchart TB
    CONFIG_PATH["app::config_path"]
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

    CONFIG_PATH --> FILE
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

```mermaid
flowchart LR
    TOML["config.toml"] --> FIELDS["FIELDS table: name, type, default, range, setter"]
    FIELDS --> APPCONFIG["AppConfig with private fields"]
    APPCONFIG --> ACCESSORS["checked accessors used by the engines"]
```

### Sections outside `AppConfig`

| Section | Fields | Behavior |
| --- | --- | --- |
| `[gdrive]` | `client_id`, `client_secret` | Strings, trimmed. Both must be non-empty. Otherwise `gdrive` is `None` and the app starts without Google Drive. |
| `[local]` | `authorize_delay_ms` | Integer from 0 to 3,600,000, default 3,000. Used only by the `dev-local-provider` build; parsed and validated in normal builds but unused. |

A missing Google Drive identity is not an error at startup. A later `ConnectAccount` fails with `app.config.gdrive_missing`. An empty or partial `[gdrive]` pair likewise yields no identity.

```mermaid
flowchart TD
    FILE["config.toml"] --> G["gdrive.client_id and client_secret"]
    FILE --> L["local.authorize_delay_ms"]
    G --> G2{"both non-empty?"}
    G2 -- yes --> G3["GDriveConfig"]
    G2 -- no --> G4["None, later ConnectAccount fails with app.config.gdrive_missing"]
    L --> L2["0 to 3600000, default 3000, used only with dev-local-provider"]
```

### Builder-only settings

These are not configuration keys. `bootstrap_daemon` or a test passes them directly to `UnifsAppBuilder`.

| Setting | Default | Rule |
| --- | --- | --- |
| Command channel capacity | 64 in `UnifsAppBuilder::new`; 128 in `daemon()` | Zero is rejected with `app.config.bus` |
| Query channel capacity | 64 in `new`; 128 in `daemon()` | Zero is rejected with `app.config.bus` |
| Event broadcast capacity | 256 in `new`; 512 in `daemon()` | Zero is rejected with `app.config.bus`; overflow is enabled |
| Database path | none, in memory | `Some(path)` opens a file; `with_local_database(true)` selects the local flavor and requires a local provider factory, otherwise `build` returns `app.provider.unsupported` |
| Cache directory | `<temp>/unifs-cache` | `bootstrap_daemon` overrides it with `<data>/cache` |
| Password at launch | false | Restores an unlocked session only when false; true deletes the stored key blob |

### Persisted vault configuration

`types::StorageConfig` is different from `AppConfig`. It is serialized into the vault snapshot and into the local SQLite projection.

| Field | Type | Default at vault creation | Validation |
| --- | --- | --- | --- |
| `vault_format_version` | `VaultFormatVersion` | 1 | Accepted versions only |
| `encryption_default` | `EncryptionMode` | Chosen by the user at creation | Enum value |
| `container_segment_size_bytes` | `u32` | 1,048,576 | 1..=16,777,216 |

Changes travel as `VaultOp::ConfigChanged` with a `StorageConfigPatch`. The UI currently changes only `encryption_default` through `SetEncryptionDefault`; format-version and segment-size patches arrive from sync or tests.

```mermaid
flowchart LR
    APPCONFIG["AppConfig: per machine, read once"] -->|"not persisted"| NONE["no vault copy"]
    STORAGECONFIG["StorageConfig: vault metadata"] --> SNAP["snapshot payload"]
    STORAGECONFIG --> PROJ["local projection meta"]
    PATCH["VaultOp::ConfigChanged with StorageConfigPatch"] --> STORAGECONFIG
```

## Where it lives in the code

| Area | Path | Related page |
| --- | --- | --- |
| Key table, defaults, ranges, setters | `crates/support/src/config/` | [support](../crates/support.md) |
| TOML loading, warnings, gdrive and local sections | `crates/app/src/config_file.rs` | [app](../crates/app.md) |
| Builder settings and bus capacities | `crates/app/src/builder/mod.rs` | [app](../crates/app.md) |
| Config and data directories | `crates/app/src/config_file.rs` | [app](../crates/app.md) |
| Startup path selection and warning logging | `crates/daemon/src/main.rs` | [daemon](../crates/daemon.md) |
| Example file | `config.toml.example` | — |
| Google Drive client identity | `crates/provider-gdrive/src/config.rs` | [provider-gdrive](../crates/provider-gdrive.md) |
| Persisted vault configuration | `crates/types/src/config.rs` | [types](../crates/types.md) |

Key rustdoc entries: [AppConfig](../api/support/struct.AppConfig.html), [build_config](../api/support/fn.build_config.html), [ConfigValue](../api/support/enum.ConfigValue.html), [argon2_bounds](../api/support/fn.argon2_bounds.html), [LoadedConfig](../api/app/struct.LoadedConfig.html), [ConfigWarning](../api/app/struct.ConfigWarning.html), [load_config_from](../api/app/fn.load_config_from.html), [config_path](../api/app/fn.config_path.html), [UnifsAppBuilder](../api/app/struct.UnifsAppBuilder.html), [GDriveConfig](../api/provider_gdrive/struct.GDriveConfig.html), [StorageConfig](../api/types/config/struct.StorageConfig.html), [RetryPolicy](../api/support/struct.RetryPolicy.html).

```mermaid
flowchart TB
    subgraph SUPPORT["support"]
        FIELDS["config/: FIELDS table, defaults, ranges, setters"]
    end
    subgraph APP["app"]
        FILE["config_file.rs: load, warnings, paths, gdrive and local sections"]
        BUILDER["builder/: settings and bus capacities"]
    end
    subgraph OTHER["other crates"]
        TYPES["types: StorageConfig"]
        GDRIVE["provider-gdrive: client identity"]
        DAEMON["daemon: startup selection, stderr warnings"]
    end
    EXAMPLE["config.toml.example"]
    FIELDS --> FILE
    FILE --> BUILDER
    TYPES --> FILE
    GDRIVE --> FILE
    EXAMPLE --> FILE
    DAEMON --> FILE
```

## Rules and invariants

- Every key is optional. A missing file, missing key or invalid value leaves the documented default in place.
- One table defines each key's name, type, default, range and setter. `AppConfig` fields are private, so every value that escapes the crate has passed the same checks.
- A value accepted into `AppConfig` is inside its range, and `transport.backoff_base <= transport.backoff_cap`.
- Unknown keys and unknown tables are ignored without a warning.
- Invalid file values are warnings, not startup failures. The library constructor `build_config` still returns typed errors; the warning behavior belongs to the file loader.
- Configuration is loaded once at startup. Commands cannot change it.
- Secrets are never logged. `GDriveConfig` redacts `client_secret` in `Debug`, and configuration warnings carry only a path, a code and a key.
- The `[local]` timing is dev-only. Without the `dev-local-provider` feature it is parsed but never used.
- `StorageConfig` is vault metadata, not a machine setting. It is persisted, validated and changed through vault operations.

```mermaid
flowchart TD
    A["configuration value"] --> B["every key is optional"]
    B --> C["missing or invalid keeps the documented default"]
    C --> D["one FIELDS table: name, type, default, range, setter"]
    D --> E["private AppConfig fields: only checked values escape"]
    E --> F{"accepted?"}
    F -- yes --> G["inside range and backoff_base <= backoff_cap"]
    F -- "file value" --> H["warning, not a startup failure"]
    F -- "library build_config" --> I["typed error"]
    K["unknown keys"] --> L["ignored silently"]
    M["loaded once at startup"] --> N["no command changes AppConfig"]
    O["StorageConfig"] --> P["vault metadata: persisted and changed by vault operations"]
```

## Limitations and trade-offs

- There is no runtime reload of `AppConfig` and no command that changes it. A changed file takes effect on the next start. Only the persisted `StorageConfig` can change at runtime, through a vault operation.
- Warnings are written to stderr only. The desktop client does not display them, so a user who starts `unifsd` from a launcher may not see a rejected key.
- Unknown keys and typos are silent. `sync.pollinterval` is ignored and the default interval stays in effect.
- A backoff relation failure discards both supplied values, not just the larger one. A user who sets only `transport.backoff_base` above the default cap loses that value and gets the default base and cap.
- `gdrive.client_secret` is stored as plaintext in `config.toml`. There is no secret manager for the OAuth client identity. The example file warns never to commit real credentials.
- `transport.concurrency_per_account` is parsed, range-checked and exposed by `AppConfig::transport_concurrency_per_account`, but no production code reads it (`crates/support/src/config/fields.rs:141-154`, `crates/support/src/config/mod.rs:121-124`). The current transport code has no concurrency limiter.
- The persisted `container_segment_size_bytes` is not the value used to encode containers. Encoding reads `AppConfig::container_segment_size` (`crates/app/src/commit.rs:29`), and no code reads the persisted field for encoding, so the two can disagree.
- Defaults exist twice: in `AppConfig::defaults` and in the `FIELDS` table. A fixture test compares 20 keys and catches drift, but a new key must be added in both places.
- `AppConfig` derives `Serialize` over its private flat fields while `Deserialize` expects nested tables through `AppConfigWire`. Serializing and deserializing the same value does not round-trip the keys.
- The local authorize delay has a fixed one-hour maximum and no configuration-key entry in `AppConfig`; it is parsed separately in `config_file`.
- `app::config_path` and `app::data_dir` are the only path definitions, and neither has a test against a platform table. A wrong XDG fallback would only show up on a machine without the variable.

```mermaid
flowchart LR
    C["config.toml"] --> L1["no runtime reload: restart to apply"]
    C --> L2["warnings go to stderr, not the desktop client"]
    C --> L3["unknown keys and typos are silent"]
    C --> L4["relation failure drops both values"]
    C --> L5["client_secret is plaintext"]
    C --> L6["concurrency_per_account is unused"]
    C --> L7["persisted segment size is not used for encoding"]
    C --> L8["defaults exist twice: FIELDS and defaults"]
    C --> L9["Serialize and Deserialize do not round-trip"]
    C --> L10["no test against the platform path table"]
```
