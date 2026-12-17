# provider-gdrive

## Purpose

`provider-gdrive` implements the [provider abstraction](../concepts/provider-abstraction.md) for Google Drive: the OAuth authorization-code flow with PKCE, the persisted credential blob, Drive REST calls, resumable uploads, ranged downloads, error mapping, quota mapping and upload rate-limit state. It is not responsible for the vault, cryptography, encryption, placement, the local database, sync policy or the local projection. It has no dependency on the vault, crypto, database, app or UI crates.

```mermaid
flowchart LR
    subgraph OWN["provider-gdrive owns"]
        O1["OAuth code flow with PKCE"]
        O2["credential blob"]
        O3["Drive REST calls"]
        O4["resumable uploads, ranged downloads"]
        O5["error, quota and rate-limit mapping"]
    end
    subgraph NOT["not responsible for"]
        N1["vault, crypto, placement"]
        N2["local database, sync policy"]
    end
```

## Position in the workspace

The crate depends on [provider-api](provider-api.md) for the `StorageProvider` and `ProviderFactory` contracts and their types, on [oauth-kit](oauth-kit.md) for PKCE generation, the loopback listener and the callback wait, and on [support](support.md) for `Clock`, `Rng` and timestamp validation. Runtime libraries are `reqwest` with rustls, `serde`, `serde_json`, `ciborium`, `tokio` (sync only), `url`, `zeroize` and `tracing`. [types](types.md) is a dev-dependency used by the test clock; the library itself does not import it.

Only [app](app.md) depends on this crate. The app reads `gdrive.client_id` and `gdrive.client_secret` from its configuration file, builds a `GDriveFactory`, and keeps it as `Arc<dyn ProviderFactory>`. The app stores and restores the opaque credential bytes; this crate never sees the credential store, the vault, the database or the bus. `scripts/check-dependency-rules.sh` forbids engine crates from depending on provider implementations, so all calls cross the `provider-api` boundary as trait objects.

```mermaid
flowchart LR
    OA["oauth-kit"] --> GD["provider-gdrive"]
    PA["provider-api"] --> GD
    SU["support"] --> GD
    GD --> APP["app: GDriveFactory as Arc dyn ProviderFactory"]
    APP --> CFG["gdrive.client_id, gdrive.client_secret"]
    GD -.->|"no access"| X["credential store, vault, database, bus"]
```

<!-- dependency-graph -->

## Dependency graph

Direct workspace dependencies and dependents, read from the Cargo manifests.

```mermaid
flowchart LR
    oauth_kit --> provider_gdrive
    provider_api --> provider_gdrive
    support --> provider_gdrive
    provider_gdrive --> app
    app["app"]
    oauth_kit["oauth-kit"]
    provider_api["provider-api"]
    provider_gdrive["provider-gdrive"]
    support["support"]
```

## Main types and traits

| Name | Rustdoc | Role |
| --- | --- | --- |
| `GDriveFactory` | [struct.GDriveFactory](../api/provider_gdrive/struct.GDriveFactory.html) | Implements `ProviderFactory`: identify, authorize, restore. Holds the config, HTTP client, clock and RNG. |
| `GDriveConfig` | [struct.GDriveConfig](../api/provider_gdrive/struct.GDriveConfig.html) | Base URLs, client identity, folder names, consent timeout, cancel poll interval and redirect path. |
| `FolderNames` | [struct.FolderNames](../api/provider_gdrive/struct.FolderNames.html) | Names of the root folder and the data, vault and recovery folders. |
| `CredentialBlob` | [struct.CredentialBlob](../api/provider_gdrive/struct.CredentialBlob.html) | Encodes and decodes the persisted refresh token as a versioned CBOR blob. |
| `SessionToken` | [struct.SessionToken](../api/provider_gdrive/struct.SessionToken.html) | Encodes the resumable upload session URI and total size as an `UploadToken`. |
| `UploadRateLimitState` | [struct.UploadRateLimitState](../api/provider_gdrive/struct.UploadRateLimitState.html) | Pure counter and streak used by the escalation rule. |
| `DriveOperation` | [enum.DriveOperation](../api/provider_gdrive/enum.DriveOperation.html) | Call context used to choose the not-found error code. |
| `map_drive_error_with_retry` | [fn.map_drive_error_with_retry](../api/provider_gdrive/fn.map_drive_error_with_retry.html) | Maps an HTTP status, `Retry-After` and Drive error body to a provider error; `map_drive_error` is the same mapping without a retry delay. |
| `map_network_error`, `map_token_exchange_error`, `map_oauth_error` | [fn.map_network_error](../api/provider_gdrive/fn.map_network_error.html), [fn.map_token_exchange_error](../api/provider_gdrive/fn.map_token_exchange_error.html), [fn.map_oauth_error](../api/provider_gdrive/fn.map_oauth_error.html) | Map transport failures, token endpoint failures and oauth-kit errors. |
| `map_quota` | [fn.map_quota](../api/provider_gdrive/fn.map_quota.html) | Turns the `storageQuota` JSON value into `QuotaState`. |
| `parse_308_range` | [fn.parse_308_range](../api/provider_gdrive/fn.parse_308_range.html) | Converts a 308 `Range: bytes=0-N` header into the next byte offset. |
| `q_escape_literal`, `q_escape_name_eq`, `q_escape_parent` | [fn.q_escape_literal](../api/provider_gdrive/fn.q_escape_literal.html), [fn.q_escape_name_eq](../api/provider_gdrive/fn.q_escape_name_eq.html), [fn.q_escape_parent](../api/provider_gdrive/fn.q_escape_parent.html) | Build and percent-encode Drive `q` filters. |
| `pick_display_identifier` | [fn.pick_display_identifier](../api/provider_gdrive/fn.pick_display_identifier.html) | Chooses email, display name or permission id from an about response. |
| `should_escalate_rate_limit`, `record_upload_success` | [fn.should_escalate_rate_limit](../api/provider_gdrive/fn.should_escalate_rate_limit.html), [fn.record_upload_success](../api/provider_gdrive/fn.record_upload_success.html) | Pure escalation predicate and success reset. |
| `GDRIVE_PIECE_ALIGNMENT` | [constant.GDRIVE_PIECE_ALIGNMENT](../api/provider_gdrive/constant.GDRIVE_PIECE_ALIGNMENT.html) | Upload piece alignment: 262,144 bytes. |

The `StorageProvider` implementation itself, `GDriveProvider`, and the upload and download session types are crate-private. Callers get `Box<dyn StorageProvider>`, `Box<dyn UploadSession>` and `Box<dyn DownloadBody>` from [provider-api](provider-api.md).

```mermaid
classDiagram
    class GDriveFactory {
      identify()
      authorize()
      restore()
    }
    class GDriveConfig {
      api_base_url
      token_base_url
      consent_base_url
      client_id
      client_secret
      folders
      consent_timeout_ms
    }
    class FolderNames
    class CredentialBlob {
      encode_refresh_token()
      decode()
    }
    class SessionToken {
      UploadToken
    }
    class UploadRateLimitState
    class DriveOperation {
      <<enumeration>>
    }
    class ErrorMapping {
      map_drive_error_with_retry()
      map_network_error()
      map_oauth_error()
      map_quota()
    }
    GDriveConfig --> GDriveFactory
    FolderNames --> GDriveConfig
    GDriveFactory --> CredentialBlob
    GDriveFactory --> SessionToken
    GDriveFactory --> UploadRateLimitState
    GDriveFactory --> DriveOperation
    GDriveFactory --> ErrorMapping
```

## How it works

The diagram shows the authorize path through oauth-kit and the token exchange, and the restore path from the stored credential blob to a provider.

```mermaid
flowchart TD
    F["GDriveFactory::authorize"] --> P["oauth-kit: PKCE, state, loopback"]
    P --> H["AuthHost::open_url"]
    H --> W["oauth-kit::await_callback"]
    W --> T["GDriveFactory::exchange_code"]
    T --> D["GDriveFactory::display_identifier"]
    D --> B["CredentialBlob::encode_refresh_token"]
    B --> C["ConnectedAccount"]
    C --> G["GDriveProvider"]
    R["GDriveFactory::restore"] --> B2["CredentialBlob::decode"]
    B2 --> G
```

### Authorization

1. `GDriveFactory::authorize` draws a PKCE verifier, its S256 challenge and a state value from the injected `Rng` (`crates/provider-gdrive/src/factory.rs:55`).
2. It binds a loopback listener through `oauth-kit::default_loopback_port` and `begin_loopback`, using `redirect_path`, `cancel_poll_interval_ms` and the clock from `AuthHost` (`crates/provider-gdrive/src/factory.rs:72`).
3. It builds the consent URL from `authorization_url` with `client_id`, the loopback `redirect_uri`, `response_type=code`, scope `https://www.googleapis.com/auth/drive.file`, `access_type=offline`, `prompt=consent`, the S256 challenge and the state. `provider_api::validate_browser_url` checks the result before the `AuthHost` opens it (`crates/provider-gdrive/src/factory.rs:116`).
4. `await_callback` waits for the redirect, validates the state and returns the authorization code, bounded by `consent_timeout_ms` and the host cancel flag (`crates/provider-gdrive/src/factory.rs:84`).
5. `exchange_code` posts `grant_type=authorization_code`, the code, redirect URI, client id, client secret and verifier to the token endpoint (`crates/provider-gdrive/src/factory.rs:120`).
6. After the exchange it checks cancellation, calls `/drive/v3/about` for the display identifier, checks cancellation again, encodes the refresh token, and returns a `ConnectedAccount` with the credential bytes and a live provider seeded with the new access token (`crates/provider-gdrive/src/factory.rs:204-231`).

### Restore and token lifecycle

`restore` decodes a `CredentialBlob` and builds a provider with no network call. `restore_with_credential_update` additionally stores a `CredentialUpdate` so a rotated refresh token can be reported to the caller.

`Auth` keeps the access token in memory and the refresh token in a `tokio::sync::Mutex`. `access_token` returns the cached token while it has more than 60 seconds left; otherwise it refreshes while holding the lock, so concurrent calls wait for one refresh result (`crates/provider-gdrive/src/auth.rs:140`). `execute` sends a request, and on a 401 refreshes once and retries the request once; a second 401 becomes `provider.auth.expired` (`crates/provider-gdrive/src/auth.rs:116`).

A refresh response can carry a rotated refresh token. The new token is encoded into a `CredentialBlob` and passed to `CredentialUpdate` before it replaces the in-memory token. If the update fails, the refresh fails as transient and the old token stays in state (`crates/provider-gdrive/src/auth.rs:198`).

`revoke` posts the current refresh token to the revocation endpoint once, then sets a flag. Every later operation returns `provider.auth.expired`, and a second `revoke` makes no request.

### Locations

The provider manages one root folder and three managed folders (data, vault, recovery) under it. `ensure_location` resolves the configured root name under the Drive `root` id, then resolves the configured name for `Data`, `Vault` or `Recovery` under that root (`crates/provider-gdrive/src/provider/mod.rs:64`).

Resolution lists children by exact name and parent. If none exists it creates a folder and lists again. It untrashes any trashed folder returned, then elects the object with the earliest `created_at` (`crates/provider-gdrive/src/provider/http.rs:202-209`). Duplicate folders are used, not deleted.

### Listing and find

`list_page` validates the page request, verifies that the location id is an untrashed folder, queries children ordered by `createdTime`, drops folder entries, untrashes trashed entries that a response still returned, and validates the page (`crates/provider-gdrive/src/provider/mod.rs:311`).

`find_by_name` validates the object name, verifies the location, then queries `name = '<name>' and '<location>' in parents and trashed = false`. It follows page tokens with 1,000 items per page, rejects a repeated or over-long token, caps the walk at 10,000 pages, untrashes matches, sorts by `created_at`, name and object id, and validates that ids are unique and the order is strict (`crates/provider-gdrive/src/provider/mod.rs:263`).

### Upload

```mermaid
flowchart TD
    A["begin_upload"] --> B["POST resumable session with metadata"]
    B --> C["Location header must match the API origin"]
    C --> D["SessionToken = session URI + total size"]
    D --> E["send_piece: offset equals session offset, piece rules"]
    E --> F["PUT with Content-Range"]
    F --> G{"status"}
    G -->|308| H["parse Range bytes=0-N, check alignment"]
    H --> I{"confirmed equals end of piece?"}
    I -->|no| T["provider.transient"]
    I -->|yes| J["advance the local offset"]
    G -->|200 or 201| K["cache the completed file"]
    G -->|401| L["refresh the token, provider.transient"]
    K --> M["finish: cached, or finalize with an empty PUT"]
    M --> N{"Drive offset equals total?"}
    N -->|no| O["provider.upload.incomplete"]
```

1. `begin_upload` validates the object name and MIME type, then starts a resumable session with a POST that carries `X-Upload-Content-Type`, `X-Upload-Content-Length` and JSON metadata (`name`, `mimeType`, `parents`) (`crates/provider-gdrive/src/provider/mod.rs:90`).
2. The `Location` header becomes the session URI. It must use the same scheme, host and port as `api_base_url` and carry no user info; otherwise the call fails with `provider.upload.session_missing` (`crates/provider-gdrive/src/provider/http.rs:28-40`).
3. The session URI and total size are encoded into a `SessionToken`, which is the resumable `UploadToken` returned to the caller.
4. `send_piece` requires the supplied offset to equal the session offset, applies the piece rules from `provider_api::piece_accepted`, and PUTs the piece with `Content-Range: bytes <start>-<end>/<total>` (`crates/provider-gdrive/src/upload.rs:206`).
5. A 308 response is parsed from `Range: bytes=0-N`; the confirmed offset is checked against the 262,144-byte alignment, and the local offset advances only to that value. If the confirmed offset differs from the end of the piece, the call returns transient.
6. A 200 or 201 response carries the completed file. The session caches it and reports the total size as the confirmed offset.
7. A 401 during `send_piece` refreshes the access token and returns transient without advancing the offset, so the caller resends the same piece (`crates/provider-gdrive/src/upload.rs:243`).
8. `finish` returns the cached completion, or finalizes with an empty PUT carrying `Content-Range: bytes */<total>` when the local offset equals the total size. A zero-length upload finalizes with `Content-Length: 0` and no `Content-Range`. If Drive confirms an offset below the total size, `finish` returns `provider.upload.incomplete` (`crates/provider-gdrive/src/upload.rs:271`).
9. `resume_upload` decodes the token, repeats the origin check, and queries the confirmed offset with `Content-Range: bytes */*` before returning the session.

### Download

```mermaid
flowchart TD
    A["open_download"] --> B["fetch file metadata"]
    B --> C{"trashed?"}
    C -->|yes| X["provider.download.not_found"]
    C -->|no| D["download_plan from capabilities and size"]
    D --> E{"plan"}
    E -->|Empty| F["empty body, no media request"]
    E -->|Window| G["GET alt=media, Range only when requested"]
    G --> H{"status"}
    H -->|206| I{"Content-Range start matches the plan?"}
    I -->|no| T["provider.transient"]
    I -->|yes| J["body with skip 0"]
    H -->|200| K["body with skip = start"]
    J --> L["bounded window, excess buffered"]
    K --> L
    L --> M{"stream ended early?"}
    M -->|yes| S["sticky provider.download.short"]
```

`open_download` fetches file metadata, rejects a trashed object as `provider.download.not_found`, and computes a plan with `provider_api::download_plan`. A start at or past the object size, or a zero-length object, returns an empty body without a media request.

The media request uses `alt=media` and adds `Range: bytes=<start>-<last>` only when the caller supplied a range. A 206 response must report the planned start in `Content-Range`, otherwise the call is transient. A 200 response to a ranged request is accepted: the body wrapper discards the first `start` bytes while streaming. The wrapper returns at most the planned window, buffers excess bytes for the next read, and converts a stream that ends early into the sticky `provider.download.short` error (`crates/provider-gdrive/src/download.rs:70-92`).

### Stat, delete and account info

`stat` fetches the file. If Drive reports it as trashed, the provider patches `trashed: false`, refetches, and returns the metadata. A failed untrash is transient.

`delete_object` uses the permanent DELETE endpoint. A 404 becomes `provider.delete.not_found`. A 403 with reason `insufficientPermissions` or `forbidden` also becomes `provider.delete.not_found`, after a warning that the object still occupies quota. Other statuses go through the normal error map.

`account_info` reads `/drive/v3/about` with `storageQuota` and user fields, then returns the display identifier and the mapped quota. `capabilities` returns the alignment, MD5 checksum algorithm and range-read support without a network call.

### Error, quota and rate-limit mapping

```mermaid
flowchart LR
    S["HTTP status"] --> M["map_drive_error_with_retry"]
    M -->|401| A["provider.auth.expired"]
    M -->|403| R{"Drive reason"}
    R -->|rate limits| RL["provider.rate_limited or daily_limit"]
    R -->|quota| Q["provider.quota_exceeded"]
    R -->|forbidden| FN["not-found by operation, or internal"]
    M -->|404| N["not-found by DriveOperation"]
    M -->|408 or 5xx| T["provider.transient"]
    M -->|429| R429["provider.rate_limited"]
    M -->|other| I["provider.internal"]
```

`map_drive_error_with_retry` maps status first: 401 to `provider.auth.expired`, 403 by Drive reason, 404 by `DriveOperation`, 408 and 5xx to transient, 429 to rate-limited with the header delay, everything else to `provider.internal` (`crates/provider-gdrive/src/error_map.rs:29`).

`Retry-After` is read from the response header, parsed as whole seconds and converted to milliseconds. The mapping functions never include the Drive message text in the error; callers see only the stable code, detail token and numeric context.

`map_quota` treats a missing, null or non-object `storageQuota` as `Unknown`. A missing or null `limit` is `Unlimited` when usage is known and `Unknown` otherwise; a numeric or numeric-string limit is `Finite`. An unparseable limit keeps the used bytes and returns `Unknown` (`crates/provider-gdrive/src/quota.rs:4`).

The upload limiter is per provider and in memory. Each rate-limited 403 observed during begin, send or finalize increments a consecutive counter and starts a streak timestamp. Three consecutive rate-limited uploads spanning at least 30 minutes produce `provider.daily_limit` with a one-hour retry delay instead of `provider.rate_limited`; any successful upload resets the counter (`crates/provider-gdrive/src/rate_limit.rs:41`).

## Key design decisions

- **OAuth work is split between oauth-kit and this crate.** oauth-kit generates PKCE material, owns the loopback listener and the callback state machine. This crate supplies the Google URLs, scope and client identity, and opens the browser through `AuthHost`. The provider-independent half stays testable without Google.
- **Only the refresh token is persisted.** The credential blob is a version byte plus canonical CBOR of one string. Access tokens live in memory and are zeroized. A restart therefore needs a refresh, not a stored short-lived secret.
- **The blob decoder requires canonical CBOR.** `decode_versioned` re-encodes the decoded value and compares it with the input. A blob that is valid CBOR but non-canonical is rejected as `provider.credentials.rejected`.
- **Refreshes are serialized.** One `tokio` mutex guards the token state, so a burst of 401s performs one refresh. A rotated refresh token is handed to `CredentialUpdate` before the in-memory copy changes.
- **The upload token is self-contained and origin-pinned.** It carries the session URI and total size, so resume needs no local session table. The URI must match the configured API origin, which prevents sending a bearer token to a host named by a compromised response.
- **Uploads use a fixed 256 KiB alignment, MD5 checksums and range reads.** `Capabilities` advertises exactly what the Drive implementation enforces; `provider_api` owns the piece and confirmed-offset rules.
- **Not-found codes are operation-specific.** A 404 from `stat`, `download`, `location`, `delete` and an upload session means different things to the caller, so the mapping takes `DriveOperation`.
- **Trashed items are untrashed defensively.** Drive queries already exclude trashed items, but `stat`, `find_by_name`, `list_page` and folder resolution untrash anything a response still returns. The tests assert this behavior.
- **Duplicate folders are resolved by earliest creation time.** Creating a folder is not atomic, so two callers can create the same name. The provider elects the earliest and does not delete the rest (`crates/provider-gdrive/src/provider/http.rs:156-162`).
- **Rate-limit escalation is local state.** Drive does not expose a daily upload budget, so the provider infers one from repeated rate limits and stops the caller with a long retry delay.
- **Response bodies are capped at 1 MiB.** Metadata and error bodies are read through `read_text`, which checks both `Content-Length` and the accumulated size. Media bytes bypass this path and stream through the download body.

```mermaid
flowchart LR
    D1["OAuth split with oauth-kit"] --> P1["provider-independent half stays testable"]
    D2["only refresh token persisted"] --> P2["restart needs a refresh"]
    D4["serialized refreshes"] --> P4["burst of 401s does one refresh"]
    D5["origin-pinned upload token"] --> P5["bearer never sent to a foreign host"]
    D6["operation-specific not-found"] --> P6["404 means different things"]
    D7["local rate-limit escalation"] --> P7["inferred daily budget, long retry"]
```

## Errors

Every failure is a [provider_api::Error](../api/provider_api/struct.Error.html) with a stable code, detail token, optional numeric context and an [ErrorKind](../api/provider_api/enum.ErrorKind.html). The crate does not define its own error type.

| Cause | Code | Kind |
| --- | --- | --- |
| HTTP 401, `invalid_grant`, second 401 after refresh, revoked account | `provider.auth.expired` | AuthExpired |
| HTTP 429, 403 `rateLimitExceeded`, 403 `userRateLimitExceeded` | `provider.rate_limited` | RateLimited |
| 403 `dailyLimitExceeded`, three consecutive rate-limited uploads spanning 30 minutes | `provider.daily_limit` | QuotaExceeded |
| 403 `storageQuotaExceeded`, 403 `teamDriveFileLimitExceeded` | `provider.quota_exceeded` | QuotaExceeded |
| Network failure, HTTP 408, 5xx, failed untrash, failed credential update | `provider.transient` | Transient |
| Cancel flag set, consent timeout, user denial | `provider.cancelled` | UserActionRequired |
| Browser open failed | `provider.authorize.browser_failed` | UserActionRequired |
| Malformed consent URL | `provider.authorize.url_invalid` | Bug |
| 404 on stat, download, location, delete or upload session | `provider.stat.not_found`, `provider.download.not_found`, `provider.location.not_found`, `provider.delete.not_found`, `provider.upload.session_missing` | NotFound |
| Download body ended before the planned length | `provider.download.short` | Integrity |
| Unreadable or non-canonical credential blob | `provider.credentials.rejected` | AuthExpired |
| Empty or oversized credential blob | `provider.credentials.empty`, `provider.credentials.too_long` | Integrity |
| Empty or oversized upload token | `provider.upload_token.empty`, `provider.upload_token.too_long` | Integrity |
| Offset mismatch, short non-final piece, incomplete finish | `provider.upload.offset_mismatch`, `provider.upload.piece_rule`, `provider.upload.incomplete` | Bug |
| Malformed JSON, missing required field, oversized metadata body, page-token loop | `provider.internal` | Bug |
| Invalid object name, MIME type, object id, timestamp or MD5 | `provider.object_name.invalid`, `provider.mime_type.invalid`, `provider.object_id.invalid`, `provider.object_info.timestamp`, `provider.checksum.invalid` | Integrity |

```mermaid
flowchart TD
    E["provider_api::Error"] --> A["AuthExpired<br/>auth.expired, credentials.rejected"]
    E --> R["RateLimited / QuotaExceeded<br/>rate_limited, daily_limit, quota_exceeded"]
    E --> T["Transient<br/>transient"]
    E --> U["UserActionRequired<br/>cancelled, browser_failed, url_invalid"]
    E --> N["NotFound<br/>stat, download, location, delete, session"]
    E --> I["Integrity<br/>download.short, credentials.*, upload_token.*"]
    E --> B["Bug<br/>upload rules, internal"]
```

Callers handle the kind, not the HTTP status. Transient and rate-limited failures are retried by the core with backoff; `retry_after_ms` carries the server delay when present. AuthExpired sends the account back through authorization. NotFound is treated as an absent object. Integrity failures surface as an integrity problem rather than a transport problem. Bug failures indicate a provider contract violation. See [error model](../concepts/error-model.md) and [transport, retries and quota](../concepts/transport.md).

A 403 with reason `insufficientPermissions` or `forbidden` maps like a 404 for stat, download, location, delete and an upload session; for upload and other operations it becomes `provider.internal`.

`map_oauth_error` maps oauth-kit timeout, cancellation and denial to cancelled; browser startup to `provider.authorize.browser_failed`; listener bind or I/O to transient; an invalid redirect path to `provider.authorize.url_invalid`; everything else to internal. `map_token_exchange_error` maps `invalid_grant` to `provider.auth.expired` and every other token response to transient.

## Configuration and features

The crate has no Cargo features.

`GDriveConfig` is the runtime configuration. `GDriveConfig::new(client_id, client_secret)` fills the defaults below; tests and calling code can override any public field.

| Field | Default | Meaning |
| --- | --- | --- |
| `api_base_url` | `https://www.googleapis.com` | Drive REST base; also the origin that upload session URIs must match. |
| `token_base_url` | `https://oauth2.googleapis.com` | Token and revocation base. |
| `consent_base_url` | `https://accounts.google.com` | Consent page base. |
| `client_id` | supplied | Google desktop client id. |
| `client_secret` | supplied | Google desktop client secret; redacted in `Debug`. |
| `folders` | see below | Root and location folder names. |
| `consent_timeout_ms` | 300,000 | Maximum wait for the redirect. |
| `cancel_poll_interval_ms` | 250 | Loopback poll interval. |
| `redirect_path` | `/oauth/callback` | Loopback redirect path. |

`FolderNames::default()` uses root `Unifs`, data `Data`, vault `Vault` and recovery `Recovery`. The app reads only `gdrive.client_id` and `gdrive.client_secret` from `config.toml`; the other fields are programmatic. See [configuration](../concepts/configuration.md).

Tunable constants that are not configuration fields:

| Constant | Value | Use |
| --- | --- | --- |
| `GDRIVE_PIECE_ALIGNMENT` | 262,144 | Non-final upload pieces and confirmed offsets. |
| `ESCALATION_MIN_CONSECUTIVE_UPLOADS` | 3 | Rate-limited uploads needed before escalation. |
| `ESCALATION_MIN_STREAK_MS` | 1,800,000 | Minimum span of that streak. |
| `ESCALATED_RETRY_AFTER_MS` | 3,600,000 | Retry delay reported by `provider.daily_limit`. |
| `PROACTIVE_REFRESH_WINDOW_MS` (private) | 60,000 | Refresh an access token this close to expiry. |
| `MAX_BODY_BYTES` (private) | 1,048,576 | Cap for JSON and error bodies. |
| `FIND_PAGE_LIMIT` (private) | 10,000 | Maximum pages walked by `find_by_name`. |
| `MAX_REFRESH_TOKEN_LEN` (private) | 4,092 | Longest accepted refresh token before CBOR framing. |

```mermaid
flowchart LR
    APP["app config.toml"] -->|"client_id, client_secret"| GC["GDriveConfig::new"]
    DEF["defaults for URLs, folders,<br/>timeouts, redirect path"] --> GC
    GC --> F["GDriveFactory"]
    K["constants: alignment 262144,<br/>escalation 3 / 30 min / 1 h,<br/>refresh window 60 s, body cap 1 MiB"] --> F
```

## Testing

The crate uses integration tests under `crates/provider-gdrive/tests`. `common/mod.rs` provides `TestClock`, a fixed-seed RNG, a config factory that points all three base URLs at a `wiremock::MockServer`, and two `AuthHost` implementations: `RecordingHost`, which captures the consent URL and can post a real loopback callback from a thread, and `FailingHost`, which fails browser opening.

Tests are organized by behavior:

- OAuth success, denial, timeout, browser failure, `invalid_grant` and display fallback (`authorize_success.rs`, `authorize_failures_and_display_fallback.rs`).
- Token refresh, concurrent refresh, proactive refresh, rotation, failed persistence and retry after 401 (`token_refresh_lifecycle.rs`, `upload_401_mid_send.rs`).
- Golden CBOR blobs for credentials and upload tokens, limits, redaction and wipe (`credential_format.rs`, `session_token_format.rs`).
- Fixture tables for error mapping, quota, `q` escaping, 308 ranges, escalation and display identifiers, plus property tests for `q_escape_literal` and `parse_308_range` (`q_and_range_properties.rs`, `range_parsing.rs`).
- Wiremock flows for locations, listing, find, upload resume, zero-length upload, ranged download, stat, delete and revoke.
- A source gate that rejects comments, `unwrap`, `expect`, `panic!` and `unsafe` in `src/*.rs`, and public items that mention `tokio::` types (`dependency_and_lint_gate.rs`).
- A log gate that captures `tracing` output and asserts that Drive response text and secrets never appear (`log_and_secret_gate.rs`).

```mermaid
flowchart TD
    T["cargo nextest run -p provider-gdrive"] --> H["common: TestClock, fixed RNG,<br/>MockServer config, RecordingHost, FailingHost"]
    T --> O["OAuth success and failures"]
    T --> TL["token refresh lifecycle, 401 mid-send"]
    T --> F["golden credential and session token blobs"]
    T --> W["wiremock flows: locations, list, find,<br/>upload, download, stat, delete, revoke"]
    T --> G["gates: source lint and log/secret gate"]
```

Run the crate's tests with:

```sh
cargo nextest run -p provider-gdrive
```

## Gotchas

- `stat`, `find_by_name`, `list_page` and `ensure_location` mutate Drive state by untrashing items. These calls can restore an object the user deleted.
- A forbidden permanent delete returns `provider.delete.not_found` even though the object may still exist and consume quota. The provider logs a warning, but the caller cannot distinguish this case from an already-deleted object.
- `Retry-After` is parsed as integer seconds only. An HTTP-date value is ignored, so the error has no retry delay.
- On an upload path, a 403 rate-limit reason is converted by the upload limiter, not by the HTTP mapper, so the response's `Retry-After` is dropped. The caller sees `provider.rate_limited` with no delay, or `provider.daily_limit` with the one-hour escalation delay.
- `read_text` returns `provider.internal` for a body over 1 MiB. A very large Drive error response is therefore reported as a bug, not as the status it describes.
- A ranged download that receives 200 skips the leading bytes instead of failing. A 206 whose `Content-Range` start does not match the plan is transient.
- The download body remembers a short stream. Every later `read_chunk` returns `provider.download.short`, even if more bytes arrive.
- A 401 during `send_piece` refreshes the token and returns transient; it does not resend the piece. The caller must retry from the same offset.
- The escalation counters are in memory and per provider instance. A restart or a new restored provider starts at zero, and the 30-minute streak must elapse again.
- The upload token is a bearer capability until Drive expires the session. The origin check limits where the provider will send it, but the token itself is not encrypted.
- Cancellation after the code exchange drops the tokens without revoking the grant, so a canceled authorization can leave a live Google grant.
- The source lint gate reads only the top level of `src`; `crates/provider-gdrive/src/provider/mod.rs` and `crates/provider-gdrive/src/provider/http.rs` are not scanned for comments or panicking helpers.
- `GDriveConfig` has public fields and a redacted `Debug`, but cloning it copies the client secret.

```mermaid
flowchart LR
    A["untrashing calls"] --> A1["can restore an object the user deleted"]
    B["forbidden delete"] --> B1["reported not_found while it may still use quota"]
    C["Retry-After integer seconds only"] --> C1["HTTP-date ignored, no delay"]
    D["ranged request gets 200"] --> D1["leading bytes skipped, not failed"]
    E["short stream remembered"] --> E1["later reads return download.short"]
    F["upload 401"] --> F1["refresh and transient, caller resends the piece"]
    G["in-memory escalation counters"] --> G1["restart resets the streak"]
```

