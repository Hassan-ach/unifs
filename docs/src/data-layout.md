# Data layout

## Overview

Unifs keeps durable state in three places: cloud objects in each connected account, one SQLite database plus a thumbnail cache on each device, and the operating-system credential store.

The cloud [Master Vault](concepts/master-vault.md) is the authoritative metadata. The SQLite projection is a derived, disposable copy. Operation journals, reservations, cached thumbnails and device identity exist only on the device.

| Area | Content | Survives deleting the data directory |
| --- | --- | --- |
| Master Vault (`Unifs/Vault`) | Key Envelope, snapshots, change records | Yes, rebuildable into a new projection |
| Recovery folder (`Unifs/Recovery`) | Recovery copies, normally five | Yes, but they are key copies, not metadata copies |
| `Data` folders | File parts, one object per contiguous byte range | Yes, but only the accounts holding them |
| `unifs.sqlite` | Projection, journals, reservations, markers | No |
| `cache/thumbs` | Thumbnail files referenced by `nodes.thumb_ref` | No, but they can be regenerated from inline record bytes on rebuild |
| OS keyring | Vault key blob and OAuth refresh tokens | Yes, but startup cannot map the entries to a vault or account without the database |

The Master account holds the vault objects and the file parts placed on it; every other account contributes its own `Data` folder, and the Backup account additionally receives a mirror of the Master Vault and recovery folders.

```mermaid
flowchart LR
    CFG["config.toml"]
    subgraph LOCAL["Local device"]
        DB["unifs.sqlite<br/>projection, journals, reservations"]
        CACHE["cache/thumbs/node-id.thumb"]
        KEYRING["OS keyring<br/>vault keys, OAuth credentials"]
        DEV["local-provider/<br/>dev build only"]
    end
    subgraph CLOUD["One connected account"]
        DATA["Unifs/Data<br/>file parts"]
        VAULT["Unifs/Vault<br/>envelope, snapshots, change records"]
        REC["Unifs/Recovery<br/>recovery copies"]
    end
    CFG -.-> DB
    VAULT -->|"rebuild and replay"| DB
    DATA -->|"part metadata"| DB
    DB -.->|"thumbnail reference; bytes written by app"| CACHE
    DB -.->|"vault and account ids select keyring slots"| KEYRING
    DEV -.->|"replaces the cloud provider in a dev-local-provider build"| DATA
```

## Local storage

### Configuration and data directories

The daemon uses the configuration path and data directory from `app::config_file` and the platform roots.

| Platform | Config | Data |
| --- | --- | --- |
| Linux and other non-Windows, non-macOS | `$XDG_CONFIG_HOME/unifs/config.toml`, else `~/.config/unifs/config.toml` | `$XDG_DATA_HOME/unifs`, else `~/.local/share/unifs` |
| macOS | `~/Library/Application Support/Unifs/config.toml` | `~/Library/Application Support/Unifs` |

When the platform root is unavailable, both fall back to the relative name `unifs`; only the IPC socket falls back to the temp directory. On macOS the config file and the data directory share `~/Library/Application Support/Unifs`. A `dev-local-provider` build uses the same paths as a cloud build.

`app::load_config_from` parses `config.toml`; a missing file, a missing key or an invalid value falls back to the documented default, and an invalid value also emits a warning. The keys that change on-disk layout are:

| Key | Default | Effect |
| --- | --- | --- |
| `container.segment_size` | 1,048,576 | Plaintext bytes per container segment for new file containers and new vault objects |
| `compression.zstd_level` | 3 | zstd level for snapshots and change records, 1 to 22 |
| `vault.decode_limit_bytes` | 134,217,728 | Maximum decoded vault payload, and maximum encoded vault object accepted before upload |
| `vault.object_limit_bytes` | 268,435,456 | Maximum vault object size read during download |
| `thumbnail.max_edge` | 160 | Longest edge of generated thumbnails |
| `transport.piece_size` | 8,388,608 | Upload piece size before rounding to provider alignment |
| `gdrive.client_id`, `gdrive.client_secret` | unset | Enables Google Drive in the cloud profile |
| `local.authorize_delay_ms` | 3,000 | Dev provider only; parsed but unused in cloud builds |

`storage_config` inside the vault is separate from `config.toml`: it holds the vault format version, the vault's default encryption mode and a segment size ([`StorageConfig`](api/types/struct.StorageConfig.html)). `encryption_default` is used when a file has no override; `container_segment_size_bytes` is stored and patched with the vault, but runtime encode profiles and range reads take the value from `container.segment_size` in `config.toml`, and an existing container header still records the size it was written with.

### Files in the data directory

| Path | Written by | Content |
| --- | --- | --- |
| `<data>/unifs.sqlite` | `bootstrap_daemon` and `db` | Projection, journals, reservations, markers, search index |
| `<data>/unifs.sqlite-wal`, `<data>/unifs.sqlite-shm` | SQLite | WAL mode companions while the database is open |
| `<data>/cache/thumbs/<node-id>.thumb` | `app::commit::write_thumbnails` and rebuild | Thumbnail bytes, path built as `thumbs/{node_id}.thumb` |
| `<data>/local-provider/` | dev provider | `local-state`, `object.key`, `objects/*.unfc`, `objects/.staging/*.unfc` |

`bootstrap_daemon` creates only the data directory. The cache directory and the `thumbs` subdirectory are created on the first thumbnail write. Thumbnail reads go through the injected filesystem port; a missing or unreadable file yields no thumbnail and logs a warning, and no checksum is verified.

The dev provider stores its state in `<data>/local-provider/local-state` (magic `UMOL`, version 2, version 1 accepted; the legacy file name `mock-state` is renamed once). Object bytes are encrypted separately in `<data>/local-provider/objects/<hex-id>.unfc` with the key in `<data>/local-provider/object.key` (mode `0600` on Unix); every object, including an already-encrypted Unifs file part or a vault object, is wrapped again in a provider-local `UNFC` container with segment size 65,536, binding id `[7; 16]`, binding number 1 and key version 1. Uploads are written to `objects/.staging` and promoted by atomic rename.

### Credentials and keys

`credstore` stores secrets under service name `unifs`. [`CredentialSlot`](api/credstore/enum.CredentialSlot.html)::`store_user` produces the keyring user name:

| Slot | Keyring user | Value |
| --- | --- | --- |
| Vault keys | `<vault-id>/keys` | CBOR key lists, at most 4,096 bytes |
| OAuth account | `<vault-id>/oauth/<account-id>` | Versioned credential blob with the refresh token, at most 4,096 bytes |

The key blob is written after vault creation, rebuild, password change and rotation, unless `password_at_launch` is enabled; then the entry is deleted and the keys stay in memory for the session. On platforms without a supported keyring, `MemoryCredStore` is used and nothing persists across restarts. The account slot is derived from the vault id and account id stored in SQLite, so a lost database leaves orphaned keyring entries that startup cannot locate.

```mermaid
flowchart LR
    DB["unifs.sqlite<br/>vault id, account ids"]
    APP["app::CoreState"]
    subgraph KEYRING["OS keyring, service unifs"]
        VK["&lt;vault-id&gt;/keys<br/>CBOR key lists"]
        OA["&lt;vault-id&gt;/oauth/&lt;account-id&gt;<br/>CredentialBlob"]
    end
    DB -->|"selects the slots"| KEYRING
    APP -->|"store, load, delete"| KEYRING
```

### Profile differences

| Aspect | Cloud profile | Dev local provider build |
| --- | --- | --- |
| Data and config directory | `unifs` (`Unifs` on macOS) | the same directory |
| Selected by | absence of `dev-local-provider` | build feature `dev-local-provider` |
| Provider | Google Drive | `provider-local` mock factory |
| Database flavor | `Database::open`, `accounts.provider = 'gdrive'` | `Database::open_local`, `accounts.provider = 'local'` |
| Database marker | `meta.schema_version = "3"` | `meta.schema_version = "local-2"` |
| Cloud folders | `Unifs/Data`, `Unifs/Vault`, `Unifs/Recovery` by name | fixed names `unifs/data`, `unifs/vault`, `unifs/recovery` in provider state |
| Extra data directory entry | none | `<data>/local-provider` |
| Config sections read | `[gdrive]` used, `[local]` parsed but unused | `[gdrive]` ignored, `[local]` used |

## SQLite schema

The SQLite database is the [local projection](concepts/local-projection.md): queryable state derived from the vault, plus device-local operational rows.

```mermaid
flowchart LR
    SNAP["snapshot + contiguous change records"]
    subgraph PROJECTION["Projection, rebuilt"]
        NODES["nodes"]
        PARTS["parts"]
        ACCOUNTS["accounts"]
        NAMES["node_names"]
    end
    subgraph LOCAL["Local-only rows, kept on rebuild"]
        JOURNAL["journal"]
        RES["reservations"]
        CR["command_results"]
        ACK["recovery_ack"]
        SYNC["sync_state"]
    end
    SNAP -->|"rebuild and replay"| PROJECTION
```

`db` opens the same file name in both profiles through [`Database`](api/db/struct.Database.html) and configures `PRAGMA foreign_keys = 1` and `journal_mode = WAL`. The cloud flavor migrates through `SCHEMA_V1`, `SCHEMA_V2` (`command_results`) and `SCHEMA_V3` (`recovery_ack`); the local flavor executes `crates/db/src/local_schema.sql` once and then adds `recovery_ack` to older files. Both set `PRAGMA user_version = 3`.

The only schema difference between the two flavors is the `accounts.provider` check: `'gdrive'` in `SCHEMA_V1`, `'local'` in `local_schema.sql`. `meta.schema_version` records `"3"` or `"local-2"`; opening a database with the wrong flavor or a newer version returns `db.schema.unsupported`.

All row ids are 16-byte BLOBs; text columns such as `accounts.display_identifier`, `parts.provider_object_id` and `parts.cloud_object_name` are not identifiers of that kind.

| Table | Purpose | Primary key | Foreign keys and derived data |
| --- | --- | --- | --- |
| `meta` | Device and vault metadata key/value store | `key` TEXT | None; values reference `vault_id`, `device_id`, revisions and encoded configs |
| `accounts` | One row per connected account | `account_id` BLOB | None; triggers enforce at most one `master` |
| `nodes` | Folder and file tree projection | `node_id` BLOB | `parent_id` references `nodes.node_id` (`ON DELETE CASCADE`); at most one root, required to be a folder |
| `parts` | One row per cloud object holding a byte range of a file | `(file_id, part_index)` | `file_id` references `nodes` (`CASCADE`), `account_id` references `accounts` (`RESTRICT`) |
| `journal` | Operation journal and idempotency record | `operation_id` BLOB | None; payload is opaque CBOR selected by `kind` |
| `reservations` | Bytes reserved per in-flight transaction and account | `(transaction_id, account_id)` | `account_id` references `accounts` (`CASCADE`); `transaction_id` matches a pending journal row by convention, with no foreign key |
| `sync_state` | Last known remote revision, poll time and envelope revision | `key` TEXT | None |
| `command_results` | Completed mutating bus commands for replay detection | `request_id` BLOB | None |
| `node_names` | FTS5 full-text index of node names | None (virtual table) | `node_id` stores `lower(hex(nodes.node_id))`; maintained by triggers |
| `recovery_ack` | Device-local acknowledgment of the current recovery set | `vault_id` BLOB | None |

### Core projection tables

The diagram shows the core projection tables and their foreign keys; `node_names` is an FTS5 mirror of `nodes.name` maintained by triggers.

```mermaid
erDiagram
    nodes |o--o{ nodes : "parent_id"
    nodes ||--o{ parts : "file_id"
    accounts ||--o{ parts : "account_id"
    nodes ||--|| node_names : "populated by trigger"
    accounts {
        BLOB account_id PK
        TEXT provider
        TEXT status
        TEXT role
    }
    nodes {
        BLOB node_id PK
        BLOB parent_id FK
        TEXT kind
        TEXT name
        TEXT encryption_mode
        INTEGER key_version
        TEXT status
        TEXT thumb_ref
    }
    parts {
        BLOB file_id PK
        INTEGER part_index PK
        INTEGER byte_offset
        INTEGER byte_length
        BLOB account_id FK
        TEXT cloud_object_name
        TEXT status
    }
    node_names {
        TEXT node_id
        TEXT name
    }
```

`nodes.parent_id` is nullable only for the root folder. `parts` rows must be contiguous from offset zero, and their lengths must sum to `nodes.stored_size_bytes` when that column is set.

| Table | Enforced constraints |
| --- | --- |
| `accounts` | 16-byte id; provider literal depends on flavor; status `active` or `disconnected`; role `master`, `secondary` or `backup`; one master via `accounts_single_master_insert` and `accounts_single_master_update`; `provider_references` is CBOR and currently always an empty map |
| `nodes` | 16-byte id; name 1 to 255 characters; kind `file` or `folder`; root must be a folder with `parent_id NULL`; `nodes_single_root` allows at most one root; parent must be a folder via triggers; folder `mime_type` is null and folder status is `complete`; a `complete` or `flagged` file must have `stored_size_bytes`; `app_hash` is exactly 32 bytes; status `complete`, `flagged`, `deleting` or `pending` |
| `parts` | Non-negative index and offset, positive length; `cloud_object_name` exactly 32 characters; only files can own parts; status `pending`, `complete`, `verified` or `deleting` |
| `journal` | 16-byte operation id; the nine kinds below; state `pending`, `applied` or `failed`; `updated_at >= created_at` |
| `reservations` | 16-byte transaction id; non-negative byte count; `(transaction_id, account_id)` unique |
| `node_names` | `node_id` unindexed, `name` tokenized with `unicode61`; insert, delete and name-update triggers keep it aligned with `nodes` |
| `recovery_ack` | 16-byte vault id; `acknowledged` is 0 or 1; a missing row means not acknowledged |

`nodes` and `parts` project [`NodeRecord`](api/types/struct.NodeRecord.html) and [`PartRecord`](api/types/struct.PartRecord.html). `nodes` stores `provider_hash` as CBOR `ProviderHash {algorithm, digest}`, `app_hash` as 32 raw BLAKE3 bytes, `media_metadata` as CBOR, and `thumb_ref` as the cache path `thumbs/<node-id>.thumb`. `parts` stores `provider_modified_at` twice: the provider string and, when parseable, `provider_modified_ms`.

### Journals, reservations and local markers

The diagram shows the journal, reservation and marker tables; among them only `reservations.account_id` is a declared foreign key, while `reservations.transaction_id` refers to a pending journal row by convention.

```mermaid
erDiagram
    journal ||--o{ reservations : "transaction_id, logical"
    accounts ||--o{ reservations : "account_id"
    journal {
        BLOB operation_id PK
        TEXT kind
        TEXT state
        BLOB payload
    }
    reservations {
        BLOB transaction_id PK
        BLOB account_id PK
        INTEGER reserved_bytes
    }
    accounts {
        BLOB account_id PK
    }
    meta {
        TEXT key PK
        BLOB value
    }
    sync_state {
        TEXT key PK
        TEXT value
    }
    command_results {
        BLOB request_id PK
        INTEGER completed_at
    }
    recovery_ack {
        BLOB vault_id PK
        INTEGER acknowledged
    }
```

`journal` has nine [`JournalKind`](api/db/enum.JournalKind.html) values: `vault_apply`, `rebuild`, `upload`, `delete`, `migration`, `password_change`, `vault_key_rotation`, `recovery_set_replacement` and `master_account_move`.

| Kind | Payload | Lifecycle |
| --- | --- | --- |
| `vault_apply` | CBOR `{revision, op}` | Inserted pending before an op is applied, marked applied in the same transaction; rebuild recreates applied rows |
| `rebuild` | Empty | One applied marker row per rebuild, request id derived from the snapshot revision |
| `upload`, `delete`, `migration` | CBOR tagged `Upload`, `Delete` or `Relocation` journal | Created pending by the storage layer; a complete upload row is deleted, other terminal rows are marked applied |
| `password_change`, `vault_key_rotation`, `recovery_set_replacement`, `master_account_move` | CBOR `{state, lookup_ids, previous_lookup_ids}` | Pending across the multi-step key operation, applied at completion |

Download journals are produced by the storage layer but not persisted: `journal_kind` returns `None` for downloads, so an interruption leaves no journal row; a detected mismatch commits a `Flagged` node status instead.

| `meta.key` | Value |
| --- | --- |
| `schema_version` | `"3"` or `"local-2"` |
| `vault_id` | Vault UUID text |
| `bootstrap_vault_id` | Provisional vault UUID used before the first vault exists |
| `device_id` | Device UUID text |
| `local_revision` | Last applied vault revision, decimal |
| `storage_config` | CBOR `StorageConfig` |
| `pending_ops` | CBOR `Vec<PendingVaultOpSummary>` |
| `rotation` | CBOR `RotationMarker {scope, device_id, started_at}` |
| `recovery_lookups` | Comma-separated 32-hex recovery lookup ids |

`sync_state` has exactly three keys: `remote_revision` (decimal), `last_poll` (Unix milliseconds) and `envelope_revision` (decimal); [`SyncState`](api/db/struct.SyncState.html) holds the same three fields. `command_results` records a mutating command's request id and completion time; a resubmitted request id is answered as already finished instead of executed again. `recovery_ack` is written false before the first destructive step of vault creation or key rotation and true only after the user confirms the current recovery set.

`node_names` is a standalone FTS5 table, not an external-content table. Search splits the query into alphanumeric runs, builds `"term"*` terms joined as an implicit AND, ranks with `bm25`, and joins the hex id back to `nodes`.

## Cloud storage

The core reaches every account through one [provider abstraction](concepts/provider-abstraction.md), so the layout below is the same for Google Drive and the dev local provider apart from folder names.

In the cloud profile, each account has one managed root folder named `Unifs`; inside it, `Data`, `Vault` and `Recovery`. Google Drive names come from [`FolderNames`](api/provider_gdrive/struct.FolderNames.html) and [`GDriveConfig`](api/provider_gdrive/struct.GDriveConfig.html) installs the defaults; no `config.toml` key changes them. Folders are created on demand by `ensure_location` for a [`LocationKind`](api/provider_api/enum.LocationKind.html) and resolved by name on every start; folder ids are cached in memory only and are not persisted.

```mermaid
flowchart TB
    ROOT["Unifs/"]
    DATA["Data/<br/>flat file parts"]
    VAULT["Vault/<br/>envelope, snapshots, change records"]
    REC["Recovery/<br/>recovery copies"]
    MASTER["Master account"]
    BACKUP["Backup account"]
    ROOT --> DATA
    ROOT --> VAULT
    ROOT --> REC
    MASTER -->|"writes"| VAULT
    MASTER -->|"writes"| REC
    BACKUP -.->|"mirror"| VAULT
    BACKUP -.->|"mirror"| REC
```

| Location | Object kinds | Accounts where present |
| --- | --- | --- |
| `Unifs/Data` | File parts, named by 32 lowercase hex characters | Every account used for uploads; a folder can remain empty after its parts are migrated away. Placement may split a file across accounts |
| `Unifs/Vault` | `envelope-<20-digit envelope revision>`, `snapshot-<20-digit vault revision>`, `change-<20-digit vault revision>-<8 hex>` | Master; mirrored to the Backup account |
| `Unifs/Recovery` | Recovery copies, normally five, named by 32 lowercase hex lookup ids | Master; mirrored to the Backup account |

A vault normally contains one envelope, one or more snapshots, zero or more change records above the newest snapshot, and up to five recovery copies. Object names are parsed by [`VaultObjectName`](api/vault/enum.VaultObjectName.html). File parts are flat: there is no per-file folder or file name in the provider, and the directory tree exists only in the vault. [Placement and splitting](concepts/placement.md) decides which account receives each part.

The Master account is the only producer of new vault objects. After every commit, the backup maintenance in `app::backup` copies missing vault and recovery objects from the Master to the Backup account and deletes objects that the Master no longer has; a failure sets `backup_behind` but does not roll back the commit. A Master move copies the vault and recovery folders to the target account before roles change.

No journals are stored in the cloud. A `Data` part is uploaded with the detected media MIME type and the name is random; a vault object is uploaded as `application/octet-stream`.

## Object formats

### Container header

Snapshots, change records and encrypted file parts all start with the same 57-byte header from [`ContainerHeader`](api/crypto/struct.ContainerHeader.html).

| Offset | Size | Field | Value |
| --- | --- | --- | --- |
| 0 | 4 | magic | `UNFC` |
| 4 | 1 | container version | `1` |
| 5 | 1 | content type | `1` file, `2` snapshot, `3` change record |
| 6 | 4 | key version | Big-endian `u32`, non-zero |
| 10 | 4 | segment size | Big-endian `u32`, 1 to 16,777,216 |
| 14 | 16 | binding id | Vault id for vault objects, file id for files |
| 30 | 8 | binding number | Vault revision for vault objects, `0` for files |
| 38 | 19 | nonce prefix | Random bytes from the injected RNG |

The body is split into segments of the declared size; each segment is sealed separately with XChaCha20-Poly1305 and carries a 16-byte tag. The header is associated data for every segment. The 24-byte nonce is the 19-byte prefix, then the segment index as a big-endian `u32`, then `1` for the last segment or `0` otherwise. `S` below is the header's segment size and `L` the plaintext length.

| Quantity | Rule |
| --- | --- |
| Segment count for plaintext length `L` | `1` when `L = 0`, otherwise `ceil(L / S)` |
| Stored size | `57 + L + 16 * segment_count` |
| Segment start offset | `57 + i * (S + 16)` |
| Plaintext length of the last segment | `L - i * S` |
| Empty encrypted object | 73 bytes: header plus one empty segment and its tag |

Decoding checks the magic, version, content type, non-zero key version and segment size; callers verify the binding id and number before returning plaintext, and a change record also has its expected key version checked before decryption.

### Vault objects

| Aspect | Snapshot | Change record |
| --- | --- | --- |
| Object name | `snapshot-<revision, 20 digits>` | `change-<revision, 20 digits>-<4 random bytes, 8 hex>` |
| Content type | `2` | `3` |
| Binding id | Vault id | Vault id |
| Binding number | Snapshot revision | Record revision |
| Key version | `snapshot.vault_key_version` | Key version supplied by the caller, normally the session's current Vault Key version |
| Logical payload | Canonical CBOR [`SnapshotPayload`](api/types/struct.SnapshotPayload.html) | Canonical CBOR [`ChangeRecordHeader`](api/types/struct.ChangeRecordHeader.html) |
| Compression | zstd at `compression.zstd_level` | Same |
| Stored size | `57 + compressed + 16 * segments` | Same |

The diagram shows the shared encoding order: the payload is compressed first, then cut into sealed segments under the object header.

```mermaid
flowchart LR
    P["SnapshotPayload or ChangeRecordHeader<br/>canonical CBOR"]
    Z["zstd"]
    S["segments<br/>S plaintext + 16-byte tag"]
    H["57-byte header<br/>UNFC, version 1, type, key version,<br/>segment size, binding id, binding number,<br/>19-byte nonce prefix"]
    O["provider object<br/>57 + compressed + 16 x segments"]
    P --> Z --> S --> O
    H --> O
```

Decoding requires the object name revision to equal the payload revision, the header binding to equal `(vault id, revision)`, the snapshot's `format_version` to be 1, the snapshot's `vault_key_version` to equal the header key version, and the decompressed payload to stay under `vault.decode_limit_bytes`.

### File content

| Mode | Stored bytes | Stored size for plaintext length `L` | Header |
| --- | --- | --- | --- |
| `Plain` | The original bytes, unchanged | `L` | None |
| `Encrypted` | `UNFC` header, then segmented ciphertext | `57 + L + 16 * ceil(L / S)` | Content type 1, binding `(file id, 0)` |

Both modes upload each part under a fresh random 16-byte name rendered as 32 lowercase hex characters, so the provider never sees the real name in either mode. A plain part is readable by anyone with account access; an encrypted part is opaque and authenticated per segment. The provider sees the detected MIME type in both modes.

A file is written as one stored stream and then cut into contiguous parts; each part is one provider object whose `byte_offset` is its position in that stream. The container header is at stored offset 0, normally inside the first part; a part boundary can fall inside it. A range read fetches the 57 header bytes across the parts covering offset 0 and the segments covering the requested plaintext range.

The per-file key is derived from the File Key as HKDF-SHA256(File Key, salt = file id, info = `unifs/file/v1` followed by the File Key version as a big-endian `u32`); the node records the File Key version even when the mode is `Plain`, where it is unused. The full read and write path is in [File encryption](concepts/file-encryption.md).

### Key Envelope

The Key Envelope has a 67-byte clear header and an AEAD body from `crypto::seal_envelope`; [`EnvelopeHeader`](api/crypto/struct.EnvelopeHeader.html) decodes the header and [`EnvelopeKeys`](api/crypto/struct.EnvelopeKeys.html) holds the opened key lists.

| Offset | Size | Field | Value |
| --- | --- | --- | --- |
| 0 | 4 | magic | `UNFE` |
| 4 | 2 | envelope format version | `1` |
| 6 | 8 | envelope revision | Big-endian `u64` |
| 14 | 1 | KDF id | `1`, Argon2id |
| 15 | 4 | memory | KiB, big-endian `u32` |
| 19 | 4 | iterations | Big-endian `u32` |
| 23 | 4 | parallelism | Big-endian `u32` |
| 27 | 16 | salt | Random |
| 43 | 24 | nonce | Random |

The body is the CBOR key list, sealed with XChaCha20-Poly1305 using the header as associated data and a key derived as Argon2id(password, salt, policy) followed by HKDF-SHA256 with label `unifs/envelope/v1`. The body is limited to 4,096 bytes. The key list contains 1 or 2 Vault Keys and exactly 1 File Key, each as a distinct non-zero `u32` version and a 32-byte key; the CBOR map is `{vault_keys, file_keys}`. Key versions are encrypted, while the envelope revision is readable from the header and the object name.

### Recovery copy

A recovery copy has a 30-byte header and an AEAD body from `crypto::seal_recovery_copy`; [`RecoveryKey`](api/crypto/struct.RecoveryKey.html) supplies the derivation secret.

| Offset | Size | Field | Value |
| --- | --- | --- | --- |
| 0 | 4 | magic | `UNFR` |
| 4 | 2 | format version | `1` |
| 6 | 24 | nonce | Random |

The body is the same CBOR key list, sealed with a key derived as HKDF-SHA256(recovery secret, `unifs/recovery/enc/v1`); the header is associated data and the body is limited to 4,096 bytes. The object name is the 32-lowercase-hex lookup id derived as HKDF-SHA256(recovery secret, `unifs/recovery/lookup/v1`) truncated to 16 bytes. The recovery key itself is 35 bytes (1 version byte, 32 secret bytes, 2 BLAKE3 checksum bytes) and is rendered as 56 base32 symbols in groups of four, 69 characters including hyphens; it is never stored in the cloud.

### Credentials and upload tokens

| Value | Layout | Limit | Stored in |
| --- | --- | --- | --- |
| [`CredentialBlob`](api/provider_gdrive/struct.CredentialBlob.html) | Version byte `0x01`, then canonical CBOR text string with the OAuth refresh token | 4,096 bytes | OS keyring, `<vault-id>/oauth/<account-id>` |
| Vault key blob | CBOR key list, same shape as the envelope body | 4,096 bytes | OS keyring, `<vault-id>/keys` |
| [`SessionToken`](api/provider_gdrive/struct.SessionToken.html) upload token | Version byte `0x01`, then canonical CBOR map `{session_uri, total_size}` | 8,192 bytes | `journal.payload` for a pending upload part |

Access tokens are held in memory with an expiry and refreshed from the stored refresh token; they are not persisted. The upload token contains the resumable session URI, so losing the journal row makes that upload unresumable even though already uploaded parts remain in `Data`.

## Versions

| Version | Current value | Where it is stored |
| --- | --- | --- |
| Protocol version | 1 | `PROTOCOL_VERSION` in `protocol`; reported over the bus, not persisted |
| Vault format version | 1 | `StorageConfig.vault_format_version` in `meta.storage_config` and in every snapshot; `SnapshotPayload.format_version` repeats it; values other than 1 are rejected |
| Container format version | 1 | Byte 4 of every `UNFC` header |
| Container content type tag | 1 file, 2 snapshot, 3 change record | Byte 5 of every `UNFC` header |
| Key version | Starts at 1 | Vault Key and File Key entries in the envelope; `nodes.key_version`; the container header; `SnapshotPayload.vault_key_version` |
| Envelope format version | 1 | Bytes 4 to 5 of `UNFE` |
| Envelope KDF id | 1 (Argon2id) | Byte 14 of `UNFE` |
| Envelope revision | Starts at 1 | Header bytes 6 to 13, the `envelope-<revision>` name, and `sync_state.envelope_revision` |
| Recovery copy format version | 1 | Bytes 4 to 5 of `UNFR` |
| Recovery key payload version | 1 | First byte of the 35-byte recovery payload |
| Credential and upload token wrapper | 1 | First byte of the corresponding keyring value or journal token |
| SQLite schema | 3 | `PRAGMA user_version`; `meta.schema_version` is `"3"` or `"local-2"` |
| Dev provider metadata | 2 (1 accepted) | First bytes of `<data>/local-provider/local-state` |

Vault revision counts accepted metadata states and starts at 0 with the creation snapshot. Envelope revision counts envelope writes: creation writes revision 1, a password change or recovery unlock adds one, and a Vault Key rotation writes a dual-key envelope and then a single-key envelope, so it adds two.

```mermaid
flowchart LR
    subgraph FIXED["Format versions"]
        OBJ["object formats: 1<br/>vault, container, envelope, recovery"]
        SCH["SQLite schema: 3"]
        DEV["dev provider metadata: 2<br/>1 accepted"]
    end
    ER["envelope revision<br/>creation writes 1"] -->|"password change or<br/>recovery unlock"| P["+1"]
    ER -->|"Vault Key rotation,<br/>dual then single envelope"| R["+2"]
    VR["vault revision<br/>starts at 0 with the<br/>creation snapshot"]
    KV["key version<br/>starts at 1"]
```

## Invariants

- The Master's `Unifs/Vault` objects are the only authoritative metadata. The Backup account holds a mirror, not a second writer.
- The SQLite projection is derived. `nodes`, `parts`, `accounts`, `node_names`, `local_revision`, `storage_config`, `pending_ops` and the rotation marker can be rebuilt from a snapshot plus every contiguous change record above it.
- Rebuild writes the snapshot state, replays records with `revision == previous + 1`, recreates applied `vault_apply` rows and one `rebuild` row, re-emits thumbnails from inline bytes, keeps storage and key journals, keeps `command_results` and `recovery_ack`, and restores reservations only for accounts that exist in the snapshot.
- Device identity, operation journals, upload tokens, reservations, completed-command ids, thumbnail cache files, the recovery acknowledgment and the keyring slot mapping are local-only and cannot be rebuilt from the cloud.
- A snapshot's revision must equal the revision in its object name and binding number; a change record's revision must equal both, and its `base_revision` must be lower than `revision`, with replay requiring it to equal the current revision. The envelope header also carries a revision, but no code compares it with the envelope object name; discovery orders by name and trusts the opened header.
- `parts` are ordered from index 0 with `byte_offset` contiguous from 0; their `byte_length` sum equals `nodes.stored_size_bytes` when that field is set and the node is `complete` or `flagged`.
- `nodes.thumb_ref` is present exactly when an inline thumbnail was applied; the cache file content is the record's `inline_thumbnail`. Deleting the node or clearing the thumbnail does not delete the cache file.
- At most one account has role `master`, enforced by SQLite triggers; a valid snapshot contains exactly one. At most one node has `parent_id NULL`, and it must be a folder; the snapshot validator requires exactly one root, but the table alone permits zero.
- A file's `encryption_mode` and `key_version` are fixed at creation. For an encrypted file the object header must match the node's file id; decryption uses the key derived from the node's key version, but the header key version is not compared with it. A plain file has no header.
- The vault's `storage_config.encryption_default` governs the default mode for new files; `config.toml` supplies the container segment size used for new containers and range calculations.
- `recovery_ack` becomes 0 before the first destructive step of creation or rotation and 1 only after the displayed recovery set is confirmed; a missing row means unacknowledged.

```mermaid
flowchart TB
    M["Master Unifs/Vault<br/>authoritative"]
    B["Backup account<br/>mirror only"]
    P["SQLite projection<br/>derived"]
    L["Local-only state<br/>device id, journals, tokens,<br/>reservations, command ids,<br/>thumbnails, recovery_ack,<br/>keyring mapping"]
    M -->|"snapshot + contiguous records"| P
    M -.->|"mirror"| B
    L -.->|"cannot be rebuilt from the cloud"| P
    P --> C["cross-checked<br/>revision equals name and binding,<br/>base_revision lower, parts contiguous,<br/>one master, one root"]
```

## Limitations

- File data has no redundancy. Placement assigns each part to exactly one account, and an account that is lost, or whose objects are deleted at the provider, takes those parts with it.
- Metadata redundancy depends on the Backup account. Without a backup, losing the Master account loses the vault, the envelope and the recovery copies; with a backup, the mirrored state can lag by the last failed commit.
- Recovery copies are copies of the key list, not copies of metadata. They cannot reconstruct nodes or parts without the vault objects.
- Thumbnails are stored inline in `NodeRecord.inline_thumbnail` inside snapshots and change records, at most 8,192 bytes per node, and the generated snapshot therefore grows with library size. The cache file is not an independent copy.
- Thumbnail files are never deleted when a node is deleted, a thumbnail is cleared or a rebuild no longer contains it; stale files accumulate under `cache/thumbs`.
- Download journals are not persisted, so an interrupted download restarts from the beginning; there is no resume token for reads.
- Compaction deletes change records and older snapshots according to `compaction.max_records` (100), `compaction.max_age` (7 days) and `compaction.keep_snapshots` (3). Cloud history is bounded, and a rebuild can start only from a retained snapshot.
- Normal uploads store every part with the detected MIME type, so the provider learns the media type even for encrypted files; names and contents stay opaque in encrypted mode. Migration segments use `application/octet-stream`.
- The provider can observe object sizes, upload timing and traffic, and the number of recovery copies. An encrypted file reveals an exact stored size of 57 bytes plus the plaintext plus 16 bytes per segment.
- A plain file exposes its contents to the provider; a split file cannot be opened directly from the provider in either mode because each part is only a byte range.
- The provider stores no user-visible file or folder names and no directory hierarchy: `Data` is a flat set of random-named objects, and the names and tree exist only in vault metadata.
- No scheduled file integrity scan exists. A changed or deleted provider object is noticed when the file is used, and it is flagged rather than repaired.
- The SQLite schema enforces only metadata structure, not content: `parts` rows can refer to objects that no longer exist, and thumbnail bytes have no checksum.
- The dev provider stores its encryption key beside the objects at `<data>/local-provider/object.key`; deleting or losing that file makes every dev object unreadable, and the whole directory is disposable test data.

```mermaid
flowchart LR
    L["Known limits"]
    L --> D["Durability<br/>parts on one account; metadata via Backup"]
    L --> K["Leakage<br/>sizes, timing, MIME; plain files readable"]
    L --> H["History<br/>compaction bounds it; no download resume"]
    L --> T["Thumbnails<br/>inline in records; stale cache files"]
    L --> V["Verification<br/>no scheduled scan; schema checks structure only"]
    L --> DV["Dev provider<br/>key stored beside objects"]
```
