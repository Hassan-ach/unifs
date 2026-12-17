# Provider abstraction

## What it is

`provider-api` defines the whole boundary between the core and a cloud account. `StorageProvider` covers object operations for one authorized account. `ProviderFactory` creates that provider from an interactive sign-in or from stored credential bytes.

Providers deal in provider object ids and location ids. They never see the vault, keys, real file names or encryption.

```mermaid
flowchart LR
    K["core: vault, keys, real names, encryption"] -->|"request: ids, names, bytes"| I["provider-api boundary"]
    I --> G["Google Drive API or local store"]
    G -->|"result: ObjectInfo, QuotaState"| I
    I --> K
```

## Why the project uses it

The core must not contain Google Drive API details. A trait keeps request shapes, paging, resumable uploads and error mapping inside one crate. It also gives tests a deterministic implementation with injected faults.

The boundary is deliberately narrow. `provider-api` depends only on `types` and `support`; it has no dependency on `vault`, `crypto`, `db` or `storage`. Encryption and metadata stay above the provider, so a provider stores and returns opaque bytes.

```mermaid
flowchart TD
    PA["provider-api"] --> T["types"]
    PA --> S["support"]
    PA -. "no dependency" .-> V["vault"]
    PA -. "no dependency" .-> C["crypto"]
    PA -. "no dependency" .-> D["db"]
    PA -. "no dependency" .-> ST["storage"]
```

## How it works in Unifs

### The two traits

`ProviderFactory`:

| Method | Purpose |
| --- | --- |
| `identify()` | Returns `ProviderId::Gdrive` or `ProviderId::Local`. |
| `authorize(host)` | Runs sign-in and returns a `ConnectedAccount`. |
| `restore(bytes)` | Rebuilds a provider from stored credentials without interaction. |
| `restore_with_credential_update(bytes, update)` | Same, and reports refreshed credential bytes to `CredentialUpdate`. The default implementation ignores the callback. |

`StorageProvider`:

| Method | Purpose |
| --- | --- |
| `capabilities()` | Piece alignment, provider checksum algorithm, range-read support. |
| `account_info()` | Display identifier and current `QuotaState`. |
| `ensure_location(kind)` | Returns the location id for `Data`, `Vault` or `Recovery`. |
| `begin_upload(location, name, size, mime)` | Starts a resumable upload. |
| `resume_upload(token)` | Rebuilds an upload session from a stored token. |
| `open_download(object, range)` | Starts a download body, optionally ranged. |
| `stat(object)` | Returns `ObjectInfo`. |
| `find_by_name(location, name)` | Returns every object with that name in the location. |
| `list_page(location, request, cancel)` | Returns one page of objects. |
| `delete_object(object)` | Deletes one object. |
| `revoke()` | Revokes the account's credentials at the provider. |

`UploadSession` exposes `token`, `confirmed_offset`, `send_piece` and `finish`. `DownloadBody` exposes `read_chunk`.

This diagram shows the boundary: `app` asks a `ProviderFactory` for a `StorageProvider`, then calls it with provider value types against one of three locations under the managed root.

```mermaid
flowchart LR
    APP["app (core)"]
    FACTORY["ProviderFactory"]
    PROVIDER["StorageProvider"]
    VALUES["boundary values: Credentials · ObjectName · MimeType · UploadToken"]

    APP -->|authorize / restore| FACTORY
    FACTORY -->|ConnectedAccount| APP
    FACTORY -->|creates| PROVIDER
    APP -->|stat, list_page, begin_upload, open_download| PROVIDER
    APP --- VALUES
    PROVIDER -->|ObjectInfo · QuotaState| APP

    PROVIDER --> DATA["LocationKind::Data"]
    PROVIDER --> VAULT["LocationKind::Vault"]
    PROVIDER --> RECOVERY["LocationKind::Recovery"]
    DATA --> ROOT["managed root: Unifs / unifs"]
    VAULT --> ROOT
    RECOVERY --> ROOT
```

### Boundary values

Every value that crosses the boundary is a validated newtype or a plain record.

| Value | Rule |
| --- | --- |
| `ObjectName` | 1 to 255 bytes of ASCII letters, digits, `.`, `_` or `-`. No slash. |
| `MimeType` | 1 to 255 visible ASCII bytes (33 to 126), exactly one `/`, not first or last. |
| `ProviderObjectId` | At most 256 bytes, valid UTF-8. |
| `DisplayIdentifier` | 1 to 320 characters; redacted in `Debug`. |
| `BrowserUrl` | At most 4096 bytes; `https`, or `http` on `127.0.0.1` or `localhost`. |
| `Credentials` | 1 to 4096 bytes; zeroizing. |
| `UploadToken` | 1 to 8192 bytes; zeroizing. |
| `PageRequest` | Page size 1 to 1000; token at most 1024 bytes; an empty token becomes `None`. |
| `ObjectInfo` | Id, name, an original timestamp string of at most 64 bytes, optional provider checksum. |
| `ProviderChecksumAlg` | Only `Md5`; a digest must be 16 bytes. |

### Uploads

```mermaid
sequenceDiagram
    participant Core
    participant Provider
    participant Session as UploadSession

    Core->>Provider: begin_upload(location, name, size, mime)
    Provider-->>Core: session and UploadToken
    Core->>Session: confirmed_offset()
    Session-->>Core: offset
    Core->>Session: send_piece(offset, piece, cancel)
    Session-->>Core: new confirmed offset
    Note over Core: journal the confirmed offset
    Core->>Session: finish()
    Session-->>Core: ObjectInfo
```

1. `begin_upload` receives a location id, an object name, the declared total size and a MIME type.
2. The session returns an `UploadToken`. The core stores it and can rebuild the session with `resume_upload`.
3. `confirmed_offset()` reports how many bytes the provider already holds. A resume starts from that offset.
4. `send_piece(offset, piece, cancel)` requires `offset` to equal the confirmed offset. It returns the new confirmed offset.
5. `finish()` requires the confirmed offset to equal the declared total size and returns the finished `ObjectInfo`.

`piece_accepted` is the shared rule for a piece. It checks, in order: alignment is non-zero; the piece is not empty; offset plus length does not overflow; the piece does not pass the declared size; every piece except the last is a multiple of alignment. The last piece may be short but must end at the declared size. Failures use code `provider.upload.piece_rule` with detail `empty_piece`, `overflow`, `past_end` or `misaligned`.

`confirmed_offset_accepted` accepts `0`, an aligned middle offset, and the total size even when unaligned. A provider offset past the end is `provider.upload.confirmed_offset` with `past_end`; an unaligned offset is `unaligned`.

Google Drive reports a piece alignment of 262,144 bytes (256 KiB). The core's configured `transport.piece_size` is 8 MiB by default; the storage layer rounds it down to a multiple of the provider alignment before sending a piece. Configuration keys are listed in [Configuration](configuration.md).

### Downloads

`download_plan` turns capabilities, object size and an optional `ByteRange` into a plan:

| Input | Result |
| --- | --- |
| No range | Window from `0`, length equal to the object size. |
| Range on a provider without `range_reads` | `provider.download.range_unsupported`. |
| `max_len == 0` | `provider.download.range_empty`. |
| `start >= object_size` | `DownloadPlan::Empty`. |
| Otherwise | Window at `start` with `max_len`. |

The caller loops on `read_chunk(max_len, cancel)`. `max_len` must be 1 to 16,777,216 bytes. An empty vector means the plan is exhausted. A provider may return fewer bytes than requested.

### Find and list

`find_by_name` returns objects ordered by creation time, then name, then raw object id. `validate_find_result` rejects an unsorted list or a repeated object id.

Duplicate names are allowed. `earliest_objects` returns every object that shares the earliest creation time, ordered by name and id. The core takes the first as the winner; `provider-api` deletes nothing.

`validate_list_page` checks every item, rejects more items than the requested page size, rejects repeated ids, and bounds the next token. Token meaning and reuse are provider-specific.

### Quota

`QuotaState` has three shapes: `Finite { total_bytes, used_bytes }`, `Unlimited { used_bytes }` and `Unknown { used_bytes: Option<u64> }`.

`quota_vault_fields` maps them to the stored `(total, used)` pair. Only a finite quota has a total; unlimited and unknown have no total.

### Errors

The error catalog has 40 codes. Each constructor fixes a stable code, a detail token and one `ErrorKind`. A source test fails if `Error` becomes a public enum.

Codes carry no provider text, URL, object name or credential. `Display` and `Debug` print only the code, the detail and numeric context such as `actual`, `maximum`, `offset` or `retry_after_ms`.

| Kind | Examples | Caller response |
| --- | --- | --- |
| `Transient` | `provider.transient` | Retry. |
| `RateLimited` | `provider.rate_limited` | Retry after the carried delay. |
| `QuotaExceeded` | `provider.quota_exceeded`, `provider.daily_limit` | Stop writing. |
| `AuthExpired` | `provider.auth.expired`, `provider.credentials.rejected` | Refresh or re-authorize. |
| `NotFound` | `provider.stat.not_found`, `provider.location.not_found`, `provider.upload.session_missing` | Object or session is gone. |
| `Integrity` | name, MIME, timestamp, checksum, `provider.download.short` | Data or value is wrong. |
| `Bug` | `provider.upload.piece_rule`, `provider.find.unsorted` | The caller or provider broke a rule. |
| `UserActionRequired` | `provider.cancelled`, `provider.authorize.browser_failed` | The user must act. |

### The Google Drive implementation

`GDriveFactory` builds `GDriveProvider` from `GDriveConfig`. It owns the HTTP client, the clock and the RNG used for the OAuth flow.

Locations are folders under `Unifs`: `Data`, `Vault` and `Recovery`. `ensure_location` lists by exact name and parent, creates a missing folder, and picks the earliest created match.

Uploads use a resumable session URI. `SessionToken` encodes that URI and the declared size as versioned CBOR; the provider rejects a session URI that is not on the configured API origin. Google Drive returns MD5 checksums, so `ObjectInfo.checksum` is populated for files.

The provider also detects upload rate limiting. A rate-limited upload returns `provider.daily_limit` with a retry delay of 3,600,000 ms once three uploads in a row have been rate-limited and the streak has lasted at least 30 minutes; otherwise it returns `provider.rate_limited`.

### The local implementation

`MockFactory` is an in-memory provider with optional disk persistence. It validates the same values, applies the same piece and find rules, computes MD5, enforces a quota, and can inject a named error into one operation.

`build_factory` returns a factory that identifies as `ProviderId::Gdrive`. App tests use it to exercise the Google Drive code path without the network. `build_dev_factory` and `build_dev_factory_with_reporter` identify as `ProviderId::Local` and persist state under a directory.

The local provider is installed only when the `dev-local-provider` feature is enabled on `daemon`/`app`.

`testkit::run_provider_contract` runs 26 named cases against a factory that identifies as Google Drive: identify, capabilities, account info, restore, the three locations, upload edge cases, resume, download, find duplicates, paging, delete, three cancellation cases and cleanup. The local provider implementation passes the same suite when built with `build_factory`.

### Wiring in the core

`UnifsAppBuilder` holds one optional `Arc<dyn ProviderFactory>`. The binary supplies `GDriveFactory` when `[gdrive]` is configured, or the dev factory under the feature.

At runtime `CoreState.factory` is the only factory. `connect` rejects a requested provider that differs from `factory.identify()`. `state.provider(account_id)` returns the account's live provider only while its status is active.

## Where it lives in the code

| Area | Crates and paths |
| --- | --- |
| Traits | `crates/provider-api/src/traits.rs` |
| Value types and limits | `crates/provider-api/src/values.rs`, `crates/provider-api/src/secrets.rs` |
| Validation | `crates/provider-api/src/validate.rs` |
| Pure rules | `crates/provider-api/src/rules.rs` |
| Error catalog | `crates/provider-api/src/error.rs` |
| Google Drive provider | `crates/provider-gdrive/src/provider/mod.rs`, `crates/provider-gdrive/src/provider/http.rs` |
| Google Drive factory and config | `crates/provider-gdrive/src/factory.rs`, `crates/provider-gdrive/src/config.rs` |
| Google Drive upload token | `crates/provider-gdrive/src/session_token.rs`, `crates/provider-gdrive/src/cbor.rs` |
| Local provider | `crates/provider-local/src/factory/mod.rs`, `crates/provider-local/src/provider.rs`, `crates/provider-local/src/state.rs`, `crates/provider-local/src/faults.rs` |
| Contract suite | `crates/testkit/src/contract/mod.rs` |
| Factory wiring | `crates/app/src/builder/mod.rs`, `crates/app/src/state/mod.rs`, `crates/app/src/state/session.rs` |
| Compile-time gate for the local provider | `crates/app/src/bootstrap.rs` |

Crate pages: [provider-api](../crates/provider-api.md), [provider-gdrive](../crates/provider-gdrive.md), [provider-local](../crates/provider-local.md), [testkit](../crates/testkit.md), [storage](../crates/storage.md), [app](../crates/app.md).

Rustdoc: [StorageProvider](../api/provider_api/trait.StorageProvider.html), [ProviderFactory](../api/provider_api/trait.ProviderFactory.html), [AuthHost](../api/provider_api/trait.AuthHost.html), [UploadSession](../api/provider_api/trait.UploadSession.html), [DownloadBody](../api/provider_api/trait.DownloadBody.html), [Capabilities](../api/provider_api/struct.Capabilities.html), [LocationKind](../api/provider_api/enum.LocationKind.html), [QuotaState](../api/provider_api/enum.QuotaState.html), [ObjectInfo](../api/provider_api/struct.ObjectInfo.html), [Credentials](../api/provider_api/struct.Credentials.html), [piece_accepted](../api/provider_api/fn.piece_accepted.html), [download_plan](../api/provider_api/fn.download_plan.html), [quota_vault_fields](../api/provider_api/fn.quota_vault_fields.html), [validate_capabilities](../api/provider_api/fn.validate_capabilities.html), [GDriveFactory](../api/provider_gdrive/struct.GDriveFactory.html), [GDriveConfig](../api/provider_gdrive/struct.GDriveConfig.html), [GDRIVE_PIECE_ALIGNMENT](../api/provider_gdrive/constant.GDRIVE_PIECE_ALIGNMENT.html), [MockFactory](../api/provider_local/struct.MockFactory.html), [build_factory](../api/provider_local/fn.build_factory.html), [build_dev_factory](../api/provider_local/fn.build_dev_factory.html), [run_provider_contract](../api/testkit/fn.run_provider_contract.html).

```mermaid
flowchart TD
    TS["types + support"] --> PA["provider-api<br/>traits, values, rules, errors"]
    PA --> G["provider-gdrive"]
    PA --> L["provider-local"]
    PA --> K["testkit<br/>contract suite"]
    PA --> A["app<br/>factory wiring, state"]
```

## Rules and invariants

1. `provider-api` depends only on `types` and `support`. It has no vault, crypto, database, storage or network dependency.
2. A provider sees object names, object ids, location ids, sizes, MIME types and bytes. It never sees a vault key, a plaintext file body it must interpret, or a real file name.
3. Every capability set has a non-zero piece alignment. The only accepted provider checksum algorithm is MD5 with a 16-byte digest.
4. A piece that is not the last one is a multiple of the piece alignment. The last piece ends exactly at the declared total size.
5. `send_piece` starts at the confirmed offset. A mismatch is `provider.upload.offset_mismatch`; it is not part of `piece_accepted`.
6. `finish` requires confirmed offset equal to total size, otherwise `provider.upload.incomplete`.
7. `find_by_name` is sorted by creation time, name and id, with unique ids. A list page has at most the requested number of items and unique ids.
8. `ensure_location` is idempotent: the same kind returns the same id on every call, and the three kinds return different ids.
9. `restore` and `restore_with_credential_update` do no interactive work. A `provider-api` test asserts that restore does not touch the network.
10. Cancellation is cooperative. `authorize`, `send_piece`, `read_chunk` and `list_page` check the `CancelFlag` and return `provider.cancelled`; they do not run in the background after the caller stops awaiting.
11. Errors come only from the closed catalog. A provider cannot attach free-form text to an error.
12. One runtime factory serves the vault. An account whose provider id differs from `factory.identify()` cannot be connected.

```mermaid
flowchart TD
    A["value from core"] --> B["newtype parse<br/>length, charset, limits"]
    B --> C{"valid?"}
    C -- no --> X["provider-api error"]
    C -- yes --> D["provider call"]
    D --> E["result validation<br/>sorted, unique, bounded"]
    E --> F{"valid?"}
    F -- no --> X
    F -- yes --> G["back to core"]
```

## Limitations and trade-offs

- **One provider family per process.** The core stores one factory, so a vault cannot mix Google Drive and another provider.
- **No copy or rename at the boundary.** Moving data between accounts downloads and re-uploads it, one part at a time.
- **MD5 is the only provider checksum.** It is used for provider-side integrity and change detection. The app's own integrity check uses a BLAKE3 app hash above this boundary; see [Integrity verification](integrity.md).
- **Names are ASCII and provider-visible.** Parts use opaque object names; vault objects use fixed-format names such as `snapshot-<20-digit revision>`. Neither is the user's file name, but both reveal object kind and size.
- **Duplicates are normal.** Google Drive can hold several objects with one name. The core resolves them by earliest creation; the provider layer does not clean them up.
- **Unknown quota means no placement.** `AccountCapacity::Unknown` has zero available bytes, so an account whose quota cannot be read receives no new parts.
- **Quota is re-read, not cached, for placement.** Each upload calls `account_info` for every candidate account; one failing call aborts that upload's placement step.
- **The local provider is a test double.** It is compiled in only with the `dev-local-provider` feature and is not a supported storage backend.
- **The local test factory identifies as Google Drive.** `build_factory` exists so app tests can drive the production code path; only the dev constructors identify as `Local`.
- **Google Drive rate limiting is heuristic.** The 3-upload, 30-minute rule turns repeated rate limits into a one-hour daily-limit wait; it does not know Google's real quota state.
- **The contract suite is Google-Drive-shaped.** Its identify case requires `ProviderId::Gdrive`, so the local provider runs it through the test factory, not the dev factory.
- **Paging tokens are opaque.** The core never inspects or reuses them beyond passing them back to the same provider.

```mermaid
flowchart TD
    A["provider-api"] --> H["hides:<br/>HTTP, paging, resumable sessions"]
    A --> N["does not hide:<br/>one provider family per process"]
    A --> M["does not hide:<br/>MD5 is the only checksum"]
    A --> D["does not hide:<br/>duplicate names"]
    A --> Q["does not hide:<br/>quota may be unknown"]
```
