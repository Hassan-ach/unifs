# unifs-provider-gdrive

Crate specification for the Google Drive implementation of the storage-provider contract. Companion to technical-spec.md sections 2, 3.1, 3.2, 3.3, 4.1, 4.3, 4.4, 4.5, 4.6, 6.1, 6.3, 6.4, 13, 14 and 17 phase 1b. Implements blueprint.md 3.1 (first supported provider) and the content-type rule in blueprint.md 7.2.

The trait contract (every operation, error code, bound and rule) lives in specs/unifs-provider-api.md. This spec describes only the Drive-specific choices: the OAuth flow, the HTTP protocol, the credential and session-token formats, the error mapping for Drive responses, and the pure helpers that the implementation relies on.

---

## 1. Purpose and boundaries

### 1.1 What this crate does

- Implements `ProviderFactory` for Google Drive: identifies as `gdrive`, runs the complete installed-app OAuth flow, and restores a working provider from a saved credential blob (technical-spec.md 6.1, 6.3; specs/unifs-provider-api.md 4.5).
- Implements `StorageProvider` for one connected Drive account: account info from `about.get`, ensure-location via a managed folder tree, resumable uploads with 256 KiB piece alignment, chunked downloads with range support, stat, find-by-name, list, permanent delete and revoke (technical-spec.md 6.3; specs/unifs-provider-api.md 4.6).
- Implements `UploadSession` for Drive resumable uploads, with 308 status queries for the confirmed offset (technical-spec.md 6.3; specs/unifs-provider-api.md 4.7).
- Implements `DownloadBody` for Drive object reads, full and ranged (specs/unifs-provider-api.md 4.8).
- Uses `unifs-oauth-kit` as a library for the generic OAuth helpers: PKCE S256, state, loopback listener, callback await with injected consent timeout, success and failure pages, and the browser launcher trait (technical-spec.md 6.2, 6.3; specs/unifs-oauth-kit.md 4.1 through 4.5).
- Maps Drive HTTP responses to the closed provider error catalog of specs/unifs-provider-api.md 7.2, including a daily-cap escalation heuristic for persistent upload rate limits (section 7 of this spec).

### 1.2 What this crate must never do

- Know or implement any other provider (technical-spec.md 3.2, 6.3).
- Perform I/O other than through the injected `Clock`, `Rng`, the oauth-kit listener port and browser launcher, and the reqwest HTTP client (technical-spec.md 4.1).
- Store the access token, the credential blob, the session token, the password, the keys, the recovery keys, the authorization code, a redirect URL containing a code, or file bytes in the vault, the database, the configuration or any log line (technical-spec.md 4.4, 7.7; blueprint.md 6.3, 15.3).
- Make OAuth decisions that the documents reserve for the core: the client id is permanent (technical-spec.md 6.3), the scope is `drive.file`, and the credential blob is stored by `unifs-app` in the credential store (technical-spec.md 7.7).
- Log a session URI, an authorization code, a redirect URL with a code, a credential blob, an access token, or a refresh token (technical-spec.md 4.4; section 9 of this spec).
- Use `unsafe`, or `unwrap`, `expect` or `panic` outside tests (technical-spec.md 4.1 rule 5; AGENTS.md).
- Expose a tokio or other runtime type in any public signature (technical-spec.md 4.6).

---

## 2. Place in the workspace

### 2.1 Dependencies

| Direction | Crate | What crosses the boundary |
| --- | --- | --- |
| Depends on | `unifs-provider-api` | Implements `ProviderFactory`, `StorageProvider`, `UploadSession`, `DownloadBody`; reuses every validation rule from specs/unifs-provider-api.md 4.1; maps every Drive outcome to a code in specs/unifs-provider-api.md 7.2 |
| Depends on | `unifs-oauth-kit` | PKCE verifier and challenge, state value and comparison, loopback listener, await-callback with injected consent timeout, success and failure pages, browser launcher trait (specs/unifs-oauth-kit.md 4.1 through 4.5) |
| Depends on | `unifs-support` | `Clock` and `Rng` injected into the factory (technical-spec.md 4.1; section 4.1 of this spec) |
| Depended on by | `unifs-app` | Constructs the factory, supplies the credential store and the managed folder names, runs the contract suite against a real Drive account only when the developer opts in (technical-spec.md 6.4, 17 phase 1b) |
| Must not be depended on by | every engine crate, every `unifs-ui-*`, `unifs-testkit` | Engine crates depend only on `unifs-provider-api` (technical-spec.md 3.2) |

### 2.2 Parent document sections

| Section | Role in this spec |
| --- | --- |
| technical-spec.md 3.1 | Crate row and dependency edges |
| technical-spec.md 3.2 | Engine crates never depend on this crate |
| technical-spec.md 3.3 | External crates list (section 10 of this spec) |
| technical-spec.md 4.1 | Injected time and randomness; no OS clock or OS CSPRNG |
| technical-spec.md 4.3, 4.4 | Error kinds and codes; logging bans; secret redaction |
| technical-spec.md 4.5 | Configuration defaults read by the factory constructor |
| technical-spec.md 4.6 | No runtime type in public signatures |
| technical-spec.md 6.1 | Provider contract (traits and location kinds) |
| technical-spec.md 6.3 | Drive-specific notes: scope, folder layout, alignment, error mapping, resumable sessions, quota |
| technical-spec.md 6.4 | Contract suite lives in `unifs-testkit`; not duplicated here |
| technical-spec.md 13 | Linux first, three-OS CI |
| technical-spec.md 14, 17 phase 1b | Test layers, coverage floor, first tests |
| blueprint.md 7.2 | Cloud object names are random and opaque; caller-supplied MIME type |
| specs/unifs-provider-api.md | Every trait operation, bound, error code and validation rule |
| specs/unifs-oauth-kit.md | Every OAuth helper the crate uses |

Out of scope here: the trait contract itself (specs/unifs-provider-api.md), the PKCE and loopback internals (specs/unifs-oauth-kit.md), the container and envelope formats (technical-spec.md 7), the vault (technical-spec.md 8), the database (technical-spec.md 9), placement and retry (technical-spec.md 10), sync (technical-spec.md 11).

---

## 3. Vocabulary

| Term | Meaning |
| --- | --- |
| Managed folder | The single top-level folder at the root of My Drive whose name is fixed by the factory for the life of data stored with that implementation. Default name `Unifs` (section 8). Contains three child folders: Data, Vault and Recovery |
| Location folder | One of the three child folders under the managed folder. Each corresponds to one location kind (specs/unifs-provider-api.md 5.7) |
| Drive file resource | The JSON object Drive returns for a file or folder. This crate reads only the fields it needs and never caches the whole resource |
| Resumable session URI | The opaque URL Drive returns from `files.create?uploadType=resumable`. Stored in the upload session token. Used for `send_piece`, `finish` and 308 status queries |
| 308 status query | A PUT with `Content-Length: 0` and `Content-Range: bytes */*` to the session URI. Drive replies 308 with a `Range` header indicating the confirmed offset, or 200/201 when the upload is complete, or 404 when the session has expired |
| `q` string | The Drive query language used by `files.list`. String literals are enclosed in single quotes. Inside a literal, backslash and single quote are backslash-escaped. The entire `q` value is then URL-encoded (section 6.6) |
| Access token | Short-lived bearer token for Drive API calls. Held in memory only; obtained by exchanging the refresh token. Never persisted |
| Refresh token | Long-lived token stored in the credential blob. Exchanged for an access token at the token endpoint. The only OAuth material persisted (technical-spec.md 7.7) |
| Single-flight refresh | At most one token refresh in flight per provider. Concurrent 401s wait for the same result instead of issuing parallel refresh calls |
| Display identifier | The user-visible account label. Fallback chain: `emailAddress`, then `displayName`, then `permissionId` from `about.get` (section 6.4). All three missing is an authorize failure (section 7) |
| Daily-cap escalation | A per-account in-memory heuristic that promotes persistent upload rate limits to `provider.daily_limit` with a one-hour retry-after (section 7.2) |
| Trashed encounter | The observation that a folder or object has `trashed: true`. Unifs never trashes, so this is accidental. The implementation untrashes the item via `files.update` with `trashed=false` and logs a warning (section 6.8) |

Terms defined in specs/unifs-provider-api.md 3 and specs/unifs-oauth-kit.md 3 keep those meanings here.

---

## 4. Public contract

This crate implements the traits of specs/unifs-provider-api.md. The tables below describe only the Drive-specific operations and the pure helpers that the trait implementations rely on. All other operations follow the trait contract exactly. Errors are mapped to the closed catalog of specs/unifs-provider-api.md 7.2 per section 7 of this spec.

### 4.1 Factory construction

The factory is built by `unifs-app` with: the injected `Clock` and `Rng`, a `reqwest::Client`, the three HTTP base URLs, the OAuth client id and secret, the managed folder names, the consent timeout, the cancel-poll interval and the redirect path. Every value except the clock, the RNG and the HTTP client comes from configuration (section 8). The factory is safe to share.

### 4.2 Authorize

Authorize runs the installed-app flow. The crate supplies oauth-kit with the redirect path, the injected consent timeout, a cancellation check built from the host's cancel flag, and the host's browser launcher. The flow in order:

1. Generate the PKCE verifier, challenge and state via oauth-kit (specs/unifs-oauth-kit.md 4.1, 4.2).
2. Open the loopback session via oauth-kit (specs/unifs-oauth-kit.md 4.3).
3. Build the authorization URL with scope `drive.file`, `access_type=offline`, `prompt=consent`, the PKCE challenge, the state, the redirect URI and the client id.
4. Open the URL through the host's browser launcher (specs/unifs-oauth-kit.md 4.5). On failure, close the session and return `provider.authorize.browser_failed`.
5. Await the callback via oauth-kit (specs/unifs-oauth-kit.md 4.3) with the expected state and the injected consent timeout.
6. Exchange the authorization code for tokens at the token endpoint with `grant_type=authorization_code`, the code, the redirect URI, the client id, the client secret and the PKCE verifier.
7. The token response must contain a `refresh_token`. Its absence is an authorize error: `provider.internal` (section 7).
8. Read the display identifier from `about.get?fields=user(emailAddress,displayName,permissionId)` using the fresh access token. The fallback chain is emailAddress, displayName, permissionId (section 6.4). If all three are missing, the authorize error is `provider.internal` (section 7).
9. Build the credential blob from the refresh token only (section 5.1). Return the connected account: display identifier, credential blob and a working provider.

Every intermediate secret (verifier, state, authorization code, access token used only for the `about.get` call) is wiped after use.

### 4.3 Restore

Restore decodes the credential blob (section 5.1). On success it returns a provider with the refresh token and no access token. The access token is obtained lazily on the first API call (section 6.2). A blob of legal length that cannot be decoded returns `provider.credentials.rejected` (specs/unifs-provider-api.md 4.5).

### 4.4 Provider operations

Every provider call uses the access token. If the access token is absent or within 60 seconds of expiry (proactive refresh, section 6.2), the provider refreshes before the call. If a call returns 401, the provider does a single-flight refresh and retries once (section 6.2).

The Drive-specific behaviour for each trait operation:

| Trait operation | Drive-specific behaviour |
| --- | --- |
| capabilities | Constants: alignment 262144, checksum algorithm `md5`, range reads supported |
| account_info | `about.get?fields=storageQuota,user(emailAddress,displayName,permissionId)`. Quota mapping per section 6.3. Display identifier uses the same fallback chain as authorize (section 6.4) |
| ensure_location | Resolves the managed folder by name at the root of My Drive, then the kind folder under it. Both use `files.list` with a `q` string. Duplicate folders: earliest creation time wins; losers left in place. A trashed candidate is untrashed on encounter and included in the election (section 6.8). A missing folder is created. The second list after a create covers a folder created by another device at the same time |
| begin_upload | `files.create?uploadType=resumable` with the object name, the total size, the MIME type and explicit `fields`. The session URI goes into the session token |
| resume_upload | Decodes the session token and queries the session URI (308 status query, section 6.7) to obtain the confirmed offset. A 404 on the session URI is `provider.upload.session_missing` |
| open_download | `files.get?alt=media&fileId=...` with optional `Range` header. Full and ranged reads are supported |
| stat | `files.get?fields=...` with explicit field list. A trashed object is untrashed on encounter and then returned normally (section 6.8). An absent object is `provider.stat.not_found` |
| find_by_name | `files.list` with a `q` that matches the name in the location folder. Trashed matches are untrashed on encounter and included in the results (section 6.8). Results ordered by the sort key of specs/unifs-provider-api.md 6.4 |
| list_page | `files.list` with the location folder as parent, explicit `fields`, page token and page size. Trashed objects are untrashed on encounter and included in the page (section 6.8) |
| delete_object | `files.delete?fileId=...`. A 403 with `insufficientPermissions` or `forbidden` is mapped to `provider.delete.not_found` with a warn-level log; the object still occupies quota (specs/unifs-provider-api.md 4.6; technical-spec.md 10.6). Only a 401 maps to `provider.auth.expired` |
| revoke | Calls the token revocation endpoint. Objects and folders remain. A second call succeeds |

### 4.5 Upload session

A session wraps one Drive resumable upload. The token carries the session URI (section 5.2).

| Operation | Drive-specific behaviour |
| --- | --- |
| send_piece | PUT to the session URI with `Content-Range: bytes <start>-<end>/<total>` and the piece bytes. Drive replies 308 (in progress) or 200/201 (complete). On a 401 mid-send, the provider does a single-flight refresh and returns `provider.transient` to the caller; the core re-queries the confirmed offset and resends the piece from that offset |
| finish | PUT with `Content-Length: 0` for a zero-length upload, or the final piece for a non-zero upload. Drive replies with the file resource. The object info is built from the resource (section 6.9) |

### 4.6 Download body

A body wraps one Drive `files.get?alt=media` response. The size is fixed at open. Range reads use the HTTP `Range` header.

### 4.7 Pure helpers

These operations are pure and have no I/O.

| Operation | Input | Output | Rule |
| --- | --- | --- | --- |
| q_escape_literal | Text | Escaped text enclosed in single quotes | Backslash and single quote are backslash-escaped inside the literal (section 6.6) |
| q_escape_name_eq | Object name | `q` value for exact-name match in a parent | Combines `q_escape_literal` with the Drive `name = '...' and '...' in parents and trashed = false` shape, then URL-encodes the result. The `trashed = false` clause is included in the `q` text but trashed objects encountered in the response are still untrashed (section 6.8) |
| parse_308_range | Optional `Range` header text, total size | Confirmed offset | Section 6.7 |
| map_quota | `storageQuota` JSON | Quota state | Section 6.3 |
| pick_display_identifier | `user` JSON | Display identifier text, or authorize error | Section 6.4 |
| map_drive_error | HTTP status, Drive error JSON, operation kind | Provider code | Section 7 |
| should_escalate_rate_limit | Per-account rate-limit state, injected clock | Boolean | Section 7.2 |

---

## 5. Data and formats

### 5.1 Credential blob

Version-prefixed CBOR (via `ciborium`). Carries only the refresh token; no access token, no URLs.

| Field | Size | Notes |
| --- | --- | --- |
| version | 1 byte | Value 1 in first release |
| refresh_token | variable | UTF-8, 1 to 4092 bytes after the version byte. Total blob length 3 to 4096 inclusive |

The blob is wiped on drop. `Debug` renders `[redacted]`. No `Display` impl.

### 5.2 Upload session token

Version-prefixed CBOR (via `ciborium`). Carries the resumable session URI and the total size the session was started with.

| Field | Size | Notes |
| --- | --- | --- |
| version | 1 byte | Value 1 in first release |
| session_uri | variable | UTF-8, 1 to 8191 bytes after the version byte. Total token length 2 to 8192 inclusive |
| total_size | variable | Unsigned CBOR integer. The total byte count given to `begin_upload`; required so a restored session can enforce piece and finish rules |

The token is wiped on drop. `Debug` renders `[redacted]`. No `Display` impl.

### 5.3 Drive file resource fields

The crate requests only the fields it needs on every `files.*` call. The field list is explicit and does not change per call kind except where noted.

| Field | Used by | Notes |
| --- | --- | --- |
| id | every response | Provider object id |
| name | every response | Object name |
| mimeType | every response | Used to distinguish folders from files |
| size | stat, upload finish | Decimal string from Drive |
| md5Checksum | stat, upload finish | 16-byte MD5 digest as hex |
| createdTime | every response | Provider creation time |
| modifiedTime | stat, upload finish | Provider modification time |
| trashed | every response | Boolean; section 6.8 |

### 5.4 Managed folder names

| Folder | Default name |
| --- | --- |
| Managed root | `Unifs` |
| Data | `Data` |
| Vault | `Vault` |
| Recovery | `Recovery` |

Names are configurable at factory construction and are stable for the life of data stored with that implementation (technical-spec.md 6.3).

### 5.5 Versioning

The credential blob and the session token carry a one-byte version. A version the decoder does not recognise is `provider.credentials.rejected` or `provider.upload.session_missing` respectively.

---

## 6. Behavior

### 6.1 Token lifecycle

The provider holds a cached access token and its expiry instant (read from the token response's `expires_in` field, applied to the injected clock). Before every API call, if the access token is absent or within 60 seconds of expiry, the provider refreshes. A refresh is single-flight: at most one refresh per provider at a time; concurrent callers wait for the same result.

On a 401 response, the provider does a single-flight refresh and retries the call once. If the retry still returns 401, the error is `provider.auth.expired`. If the refresh itself fails with `invalid_grant`, the error is `provider.auth.expired`. If the refresh fails with a network error, the error is `provider.transient`.

On a 401 mid-`send_piece`, the provider does a single-flight refresh and returns `provider.transient` to the caller without advancing the confirmed offset. The core re-queries the confirmed offset via the session and resends the piece from that offset.

### 6.2 Authorize flow detail

The authorization URL contains: `client_id`, `redirect_uri` (from oauth-kit), `response_type=code`, `scope=drive.file`, `access_type=offline`, `prompt=consent`, `code_challenge` (S256 of the verifier), `code_challenge_method=S256`, `state`.

The token exchange sends `grant_type=authorization_code`, `code`, `redirect_uri`, `client_id`, `client_secret`, `code_verifier`.

A token response without `refresh_token` is an authorize error: `provider.internal`.

A refresh response may carry a new `refresh_token`. The provider replaces its in-memory token and reports the re-encoded credential blob through the optional credential-update sink supplied when the provider was restored (specs/unifs-provider-api.md 4.5, 7). Authorization-code responses that omit a refresh token remain `provider.internal`.

### 6.3 Quota mapping

`map_quota` reads the `storageQuota` object from `about.get`.

| `storageQuota` content | Quota state |
| --- | --- |
| Missing entirely | `Unknown`, `used_bytes` absent |
| Present, `limit` absent | `Unlimited`, `used_bytes` = `usage` |
| Present, `limit` present | `Finite`, total = `limit`, used = `usage` |

Drive v3 has no `unlimited` field. Pooled org storage reports org-wide figures, not per-user.

### 6.4 Display identifier

`pick_display_identifier` reads the `user` object from `about.get`.

| Field present | Result |
| --- | --- |
| `emailAddress` | Its value |
| `emailAddress` absent, `displayName` present | `displayName` |
| both absent, `permissionId` present | `permissionId` |
| all three absent | Authorize error: `provider.internal` |

Drive's documentation states `emailAddress` may be absent; the fallback chain covers this. A field that is present with an empty string is treated as absent and falls through to the next field.

### 6.5 Ensure-location detail

For the managed root, then for the kind folder under it:

1. `files.list` with a `q` that matches the name in the parent and `trashed = false`, ordered by `createdTime`.
2. When the list is non-empty, the location winner is the earliest-created folder (specs/unifs-provider-api.md 6.5). No folder is created.
3. When the list is empty, create one folder, list again, and use the location winner of the second list.
4. Losing duplicates are left in place.

A matching folder that has `trashed: true` is encountered: the provider calls `files.update` with `trashed=false`, logs a warning, and then uses the untrashed folder. Trashed candidates that are untrashed are included in the earliest-wins election; they are not excluded.

### 6.6 `q` string escaping

A `q` string literal is enclosed in single quotes. Inside the literal, every `\` becomes `\\` and every `'` becomes `\'`. The entire `q` value is then URL-encoded using standard percent-encoding.

`q_escape_name_eq` for a folder name `n` in parent `p` produces: `name = '<escaped n>' and '<escaped p>' in parents and trashed = false`. The `trashed = false` clause excludes trashed objects from the Drive-side response, but trashed objects encountered in the response (for example through a race with another client) are still untrashed (section 6.8).

### 6.7 308 status query and confirmed offset

`parse_308_range` takes the optional `Range` header text and the total size:

1. Absent header: confirmed offset is 0.
2. Header of the form `bytes=0-N`: confirmed offset is N+1.
3. Any other form: `provider.upload.session_missing` (the session is in an unexpected state).

A 308 with a confirmed offset equal to the total size means the upload is complete; the caller proceeds to finish.

A 404 on the session URI (from a status query or a send) is `provider.upload.session_missing`.

### 6.8 Trashed encounters

Unifs never trashes. A folder or object with `trashed: true` is accidental.

On encounter (via stat, find_by_name, list_page, or ensure_location), the provider calls `files.update` with `trashed=false` and logs a warning. After a successful untrash, the operation continues as if the item were not trashed: stat returns its info, find_by_name and list_page include it, ensure_location uses it.

If the untrash call itself fails, the error is `provider.transient`. The item is not returned as not_found and is not silently omitted.

### 6.9 Upload finish

`finish` reads the file resource from the final Drive response and builds the object info:

| Object info field | Source |
| --- | --- |
| Provider object id | `id` |
| Name | `name` |
| Size | `size` (decimal string, parsed) |
| Creation time | `createdTime` |
| Modification time | `modifiedTime` |
| Checksum | `md5Checksum` (hex, parsed to 16 bytes) |

### 6.10 Zero-length upload

A zero-length upload is `begin_upload` (which starts the resumable session), then `finish` immediately. `finish` sends a PUT to the session URI with `Content-Length: 0` and no body. Drive replies with the file resource. No `send_piece` is performed.

### 6.11 Concurrency

The factory, the provider, the session and the download body follow the concurrency rules of specs/unifs-provider-api.md 6.9. The provider's refresh lock is per-account (one lock per provider instance), not shared across accounts on the same factory.

### 6.12 Crash points

This crate has no journal. The crash contract is the token plus a later 308 status query (section 6.7) are enough to resume a session that still exists. The core persists the session token and the confirmed offset; journal states live in `unifs-storage` and `unifs-db` (technical-spec.md 10.2).

---

## 7. Errors

### 7.1 Error mapping

Every Drive HTTP response is mapped to a code in the closed catalog of specs/unifs-provider-api.md 7.2 by `map_drive_error`. The mapping is total.

| HTTP status | Drive error reason (if 4xx JSON) | Operation kind | Provider code | Kind |
| --- | --- | --- | --- | --- |
| 401 | (any) | any | Single-flight refresh, then retry once. If the retry still fails: `provider.auth.expired` | AuthExpired |
| 403 | `userRateLimitExceeded` | any | `provider.rate_limited` (short-term rate limit, or daily-cap escalation per 7.2) | RateLimited |
| 403 | `rateLimitExceeded` | any | `provider.rate_limited` | RateLimited |
| 403 | `storageQuotaExceeded` | any | `provider.quota_exceeded` (no retry-after; account full) | QuotaExceeded |
| 403 | `dailyLimitExceeded` | any | `provider.daily_limit` (temporarily unavailable; one-hour retry-after unless the server supplies one) | QuotaExceeded |
| 403 | `teamDriveFileLimitExceeded` | any | `provider.quota_exceeded` (no retry-after; the shared-drive file limit is reached) | QuotaExceeded |
| 403 | `insufficientPermissions` or `forbidden` | delete | `provider.delete.not_found`, warn-logged | NotFound |
| 403 | `insufficientPermissions` or `forbidden` | object read or session ops | Contextual `provider.*.not_found` | NotFound |
| 403 | other | any | `provider.internal` | Bug |
| 404 | (any) | object read | Contextual `provider.*.not_found` | NotFound |
| 404 | (any) | session URI | `provider.upload.session_missing` | NotFound |
| 408 | (any) | any | `provider.transient` | Transient |
| 429 | (any) | any | `provider.rate_limited` | RateLimited |
| 5xx | (any) | any | `provider.transient` | Transient |
| Other 4xx | (any) | any | `provider.internal` | Bug |
| Network error | n/a | any | `provider.transient` | Transient |

Token-exchange errors:

| Token exchange outcome | Provider code | Kind |
| --- | --- | --- |
| `invalid_grant` | `provider.auth.expired` | AuthExpired |
| Other OAuth error | `provider.transient` | Transient |
| Network error | `provider.transient` | Transient |

### 7.2 Daily-cap escalation

`userRateLimitExceeded` is the same 403 reason for both short-term rate limits and the per-user 750 GB/day cap. To distinguish, the provider keeps a per-account in-memory rate-limit state:

| Field | Meaning |
| --- | --- |
| consecutive rate-limited upload count | Number of consecutive upload calls that returned `userRateLimitExceeded` or `rateLimitExceeded` |
| streak start instant | The injected-clock reading of the first rate-limited upload in the current streak |

Escalation fires when **both** of these hold at the moment a rate-limited upload is observed:

1. Consecutive rate-limited upload count is at least 3.
2. The injected-clock reading minus the streak start instant is at least 30 minutes.

When escalation fires, the error is promoted from `provider.rate_limited` to `provider.daily_limit` with retry-after 3600000 ms (one hour). The counter and the streak start are not reset by the escalation itself. If the next upload after the retry-after is still rate-limited, the conditions are still met and the error is escalated again with another one-hour retry-after.

The counter and streak start reset when any upload call succeeds. They are in-memory only and per-account. Non-upload calls do not affect the counter.

### 7.3 Error rendering

`Debug` and `Display` of every error show the stable code, the detail token and the numeric context only. They never include a refresh token, an access token, a session URI, an authorization code, a redirect URL containing a code, file bytes, or free-form Drive error text.

---

## 8. Configuration

| Concern | Owner | Detail |
| --- | --- | --- |
| HTTP base URLs | Factory constructor | Defaults: `https://www.googleapis.com` (API), `https://oauth2.googleapis.com` (token), `https://accounts.google.com` (consent). Overridable for testing |
| OAuth client id and secret | Factory constructor | Embedded constants; overridable for testing |
| Managed folder names | Factory constructor | Defaults in section 5.4; overridable |
| Consent timeout | `unifs-support` `AppConfig` (provisional, from specs/unifs-oauth-kit.md 8) | Key `oauth.consent_timeout`; default 300000 ms; range 1000 to 3600000 inclusive. Passed to oauth-kit's await_callback |
| Cancel-poll interval | `unifs-support` `AppConfig` (provisional, from specs/unifs-oauth-kit.md 8) | Key `oauth.cancel_poll_interval`; default 250 ms; range 10 to 5000 inclusive. Passed to oauth-kit's default loopback port |
| Redirect path | Factory constructor | Default `/oauth/callback`; validated by oauth-kit before the loopback session opens |
| Idle/read timeout for streams | `unifs-support` `AppConfig` | Key `gdrive.idle_timeout`; 64-bit unsigned, milliseconds; default 60000; range 1000 to 600000 inclusive. No total timeout; streams may take arbitrarily long |
| Piece alignment | This crate's capabilities value | 262144 bytes, constant for Drive (technical-spec.md 6.3) |
| Escalation thresholds | Hard-coded | Consecutive rate-limited upload count: 3. Streak duration: 1800000 ms (30 minutes). Retry-after when escalated: 3600000 ms (1 hour). Not configuration keys in v1 |

The factory reads no `AppConfig` key directly. The composing crate (`unifs-app`) supplies the values.

---

## 9. Security and privacy

| Rule | Detail |
| --- | --- |
| Refresh token | Wiped on drop in the credential blob. Redacted in `Debug`. Never logged. Never placed in an error |
| Access token | Held in memory only. Wiped after use. Never persisted, never logged, never placed in an error |
| Session URI | Wiped on drop in the session token. Redacted in `Debug`. **Never logged**, never placed in an error |
| Authorization code | Secret value from oauth-kit; wiped after the token exchange |
| PKCE verifier and state | Secret values from oauth-kit; wiped after use |
| File bytes | Never logged, never placed in an error |
| Logging | `tracing`, structured, one span per `request_id`. May log: file ids, virtual names, account ids, object names, HTTP status codes, provider object ids. **Never logs:** tokens, passwords, keys, recovery keys, authorization codes, redirect URLs with codes, file bytes, credential bytes, session URIs, free-form Drive error text |
| Revoke | Calls the token revocation endpoint. Does not delete objects or folders |
| 403-on-delete warn log | When a 403 with `insufficientPermissions` or `forbidden` on delete is mapped to `provider.delete.not_found`, a warn-level log is emitted (with the object id but not the Drive error text) |
| Trashed-encounter warn log | When a trashed item is untrashed, a warn-level log is emitted (with the object id and the folder or object name) |
| Debug | Secret-bearing types render `[redacted]`. No `Display` for secret types |
| Zeroization | Credential blob, session token, access token and all secret values from oauth-kit are wiped on drop (technical-spec.md 7.7) |

---

## 10. External crates

| Crate | Role in this crate | Source |
| --- | --- | --- |
| reqwest (rustls) | HTTP client for Drive API and token exchange | technical-spec.md 3.3 |
| serde, serde_json | Drive JSON request and response parsing | technical-spec.md 3.3 |
| ciborium | CBOR encoding for credential blob and session token | technical-spec.md 3.3 |
| url | URL encoding for `q` strings and other query parameters | technical-spec.md 3.3 |
| zeroize | Wipe secrets on drop | technical-spec.md 3.3 |
| tracing | Structured logging | technical-spec.md 3.3 |
| tokio | In-process synchronization and the runtime adapter; no tokio type in any public signature | technical-spec.md 3.3, 4.6 |
| unifs-provider-api, unifs-oauth-kit, unifs-support | Workspace crates (section 2.1) | Workspace |
| wiremock | Dev-dependency for HTTP fixtures | technical-spec.md 3.3 |
| proptest | Dev-dependency for property tests | technical-spec.md 3.3 |
| unifs-types | Dev-dependency for test clocks | Workspace |
| tracing-subscriber | Dev-dependency for the log gate | technical-spec.md 3.3 |
| unifs-support `test-util` feature | Dev-dependency only, for the fixed RNG | technical-spec.md 4.1 rule 2 |

Not used: `oauth2` (it draws randomness internally, against technical-spec.md 4.1 rule 2), `secrecy` (zeroize is enough), `rand`, `getrandom`. No other dependency without user approval (AGENTS.md).

---

## 11. Test plan

Ordered micro-features for TDD. Each begins with a failing test, verified for the right reason, and ends with fmt, clippy, nextest and the dependency-rule check for this crate. Each uses only behavior from earlier items. Layers follow technical-spec.md 14.

Behavioural provider-contract cases (upload, resume, download, stat, list, delete against a working provider) are the `unifs-testkit` suite against the mock and are not duplicated here (technical-spec.md 6.4). The items below are the gdrive-specific HTTP, OAuth and error-mapping tests.

| # | Name | Spec section | Layer | Key cases including edges and failures |
| --- | --- | --- | --- | --- |
| 1 | error_kind_mapping | 7.1, 9 | unit | Every row of section 7.1: 401 with single-flight refresh then retry once; 403 with `userRateLimitExceeded` and `rateLimitExceeded` → rate_limited; 403 `storageQuotaExceeded` → quota_exceeded (no retry-after); 403 `dailyLimitExceeded` → daily_limit with the escalated retry-after; 403 `teamDriveFileLimitExceeded` → quota_exceeded without a retry-after; 403 `insufficientPermissions`/`forbidden` on delete → delete.not_found with warn log; 403 `insufficientPermissions`/`forbidden` on object read → contextual not_found; 403 other → internal; 404 contextual not_found; 404 on session URI → session_missing; 408 → transient; 429 → rate_limited; 5xx → transient; other 4xx → internal; network error → transient; `invalid_grant` → auth.expired; rendered text of every variant contains no sample secret, token, URL, or session URI |
| 2 | credential_format | 5.1, 9 | unit, known-answer | Version-prefixed CBOR round-trip with refresh token only; wipe on drop; `Debug` is `[redacted]`; no `Display`; length 0/1/2/4096/4097; after wipe the byte view is all zeroes |
| 3 | session_token_format | 5.2, 9 | unit, known-answer | Version-prefixed CBOR round-trip with session URI; wipe on drop; `Debug` is `[redacted]`; length 0/1/2/8192/8193 |
| 4 | factory_identify_restore_capabilities | 4.1, 4.3, 4.4 | unit | `identify` returns `gdrive`; `restore` with valid blob yields a provider; with empty blob → credentials.empty; with too-long blob → credentials.too_long; with unreadable blob → credentials.rejected; `capabilities` returns alignment 262144, `md5`, range reads supported |
| 5 | authorize_success | 4.2, 6.2 | integration (wiremock) | Full flow using oauth-kit: consent page with `prompt=consent` present in the URL, loopback redirect, token exchange; connected account with display id from emailAddress (the common case); credential blob contains refresh token only; token response without refresh_token → authorize error (provider.internal) |
| 6 | authorize_failures_and_display_fallback | 4.2, 6.2, 6.4 | integration (wiremock) | User denies → provider.cancelled; consent timeout → provider.cancelled; `invalid_grant` → provider.auth.expired; browser failure → provider.authorize.browser_failed; network error during token exchange → provider.transient; display identifier fallback: emailAddress present → used; emailAddress absent, displayName present → used; both absent, permissionId present → used; all three absent → provider.internal |
| 7 | token_refresh_lifecycle | 6.1, 7.1 | integration (wiremock) | Proactive refresh 60 s before expiry succeeds and updates the cached access token; 401 triggers single-flight refresh then retry once; concurrent 401s wait for one refresh result (single-flight, per-account lock); refresh with `invalid_grant` → provider.auth.expired; refresh network error → provider.transient; retry after refresh still 401 → provider.auth.expired; 401 during send_piece → provider returns provider.transient, core re-queries offset and resends |
| 8 | account_info_and_quota | 4.4, 6.3, 6.4 | integration (wiremock) | `about.get` with finite `limit` → Finite; with `limit` absent → Unlimited with `used_bytes = usage`; with `storageQuota` missing → Unknown with `used_bytes` absent; display identifier uses fallback chain; pooled org storage note in spec |
| 9 | ensure_location | 4.4, 6.5, 6.6 | integration (wiremock) | Managed folder and subfolder creation; duplicate folders → earliest creation wins; second call returns the same id; losers left in place; trashed folder → untrashed via `files.update` with `trashed=false`, warn log emitted, folder included in election; explicit fields on every `files.*` call verified in request inspection; folder name containing a single quote tests q-string backslash escaping (section 6.6) |
| 10 | find_by_name | 4.4, 6.6, 6.8 | integration (wiremock) | Multiple objects with the same name returned ordered by creation time, then name, then id; explicit fields verified; trashed matches are untrashed on encounter and included in the results; warn log emitted for each untrash |
| 11 | upload_begin_send_finish | 4.4, 4.5, 6.7, 6.9 | integration (wiremock) | Begin returns offset 0 and a token; `send_piece` advances the confirmed offset in 262144-byte pieces; 308 Range parsing for confirmed offset; finish returns object info with md5Checksum, size, createdTime, modifiedTime; explicit fields verified |
| 12 | upload_resume_session_missing_zero_length | 4.4, 4.5, 6.7, 6.10 | integration (wiremock) | Resume with saved token at confirmed offset via 308 status query; expired session (404 on session URI) → provider.upload.session_missing; zero-length upload is begin then finish with Content-Length 0 PUT and no body; piece rule enforced for Drive's 262144-byte alignment |
| 13 | download_full_and_ranged | 4.6 | integration (wiremock) | Full download streams every byte; range download returns the requested window; explicit fields verified |
| 14 | stat_and_delete | 4.4, 6.8, 7.1 | integration (wiremock) | Stat returns object info; stat on trashed object → untrashed, warn log, object info returned (not not_found); delete uses `files.delete`; missing delete → provider.delete.not_found; 403 with `insufficientPermissions` on delete → provider.delete.not_found with warn log; explicit fields verified |
| 15 | list_pages_and_cancel | 4.4, 6.8 | integration (wiremock) | Pagination through a large location; cancel flag stops iteration and returns provider.cancelled; trashed objects are untrashed on encounter and included in the page; warn log emitted for each untrash |
| 16 | revoke | 4.4 | integration (wiremock) | Revoke calls the token revocation endpoint; objects and folders remain; second revoke succeeds |
| 17 | daily_cap_escalation | 7.1, 7.2 | unit | Per-account counter and streak start; fewer than 3 consecutive rate-limited uploads → no escalation; 3+ consecutive but less than 30 minutes → no escalation; 3+ consecutive and 30+ minutes → daily_limit with retry-after 3600000 ms; successful upload resets counter and streak; re-escalation after retry-after when cap is still hit; counter is in-memory only and per-account; non-upload calls do not affect the counter |
| 18 | log_and_secret_gate | 9 | security | Captured logs from every error and success path contain no sample secret, token, password, auth code, URL with code, or session URI; every error variant rendered without these; 403-on-delete warn log contains the object id but not the Drive error text; trashed-encounter warn log contains the object id and name but not Drive error text |
| 19 | dependency_and_lint_gate | 10, 1 | security, build | No `unsafe`; no `unwrap`/`expect`/`panic` outside tests; no runtime type in any public signature; dependency-rules script passes |

Coverage: 100 % line coverage on error mapping, credential/token encoding, 308 Range parsing, q-string escaping, quota mapping, display-identifier fallback and the daily-cap escalation state machine. At least 85 % line coverage for the crate overall (technical-spec.md 14).

---

## 12. Fixtures

| Asset | Location | Purpose |
| --- | --- | --- |
| credential_blob_v1.cbor.hex | crates/unifs-provider-gdrive/tests/fixtures/ | Version-1 CBOR credential blob with a sample refresh token; round-trip golden |
| session_token_v1.cbor.hex | crates/unifs-provider-gdrive/tests/fixtures/ | Version-1 CBOR session token with a sample session URI and total size; round-trip golden |
| drive_error_rows.txt | crates/unifs-provider-gdrive/tests/fixtures/ | One row per section 7.1 case: HTTP status, Drive reason, operation kind, expected provider code and kind |
| quota_rows.txt | crates/unifs-provider-gdrive/tests/fixtures/ | One row per section 6.3 case: storageQuota JSON fields, expected quota state and used bytes |
| display_id_rows.txt | crates/unifs-provider-gdrive/tests/fixtures/ | One row per section 6.4 case: user JSON fields, expected display identifier or authorize error |
| 308_range_rows.txt | crates/unifs-provider-gdrive/tests/fixtures/ | One row per section 6.7 case: Range header text, total size, expected confirmed offset |
| q_escape_rows.txt | crates/unifs-provider-gdrive/tests/fixtures/ | One row per section 6.6 case: input text, expected escaped literal and full q value |
| escalation_rows.txt | crates/unifs-provider-gdrive/tests/fixtures/ | One row per section 7.2 case: streak count, streak duration, expected escalation and retry-after |

Test-only fakes live in this crate's test configuration: a `wiremock`-driven Drive API server, a stepped clock, a seeded RNG and a recording browser launcher. The fixed-seed RNG of `unifs-support` is used only where a seeded sequence is needed. The `unifs-testkit` contract suite is not a fixture of this crate (technical-spec.md 6.4).

---

## 13. Done criteria

- Every operation in sections 4.1 through 4.7 is implemented and reachable from the library root or a documented public module.
- All 19 micro-features in section 11 were written red first, now pass, and followed the TDD cycle in AGENTS.md.
- Failing tests were never weakened, skipped or deleted to obtain a green build.
- The contract suite is not claimed as done by this crate; it is done when `unifs-testkit` runs it against `unifs-provider-mock`.
- The manual live-test checklist in section 14 has been run once against a real Google Drive account and the results are recorded in the commit message or a development log.
- Workspace checks pass: cargo fmt, cargo clippy with warnings denied, cargo nextest, cargo deny, cargo audit, coverage at the section 11 floor, and the dependency-rules script.
- No `unwrap`, `expect` or `panic` outside tests; no `unsafe`; no runtime type in a public signature.
- Dependency manifest matches section 10 exactly.
- Spec is consistent with blueprint.md, technical-spec.md, specs/unifs-provider-api.md, specs/unifs-oauth-kit.md, specs/unifs-types.md and specs/unifs-support.md.

---

## 14. Manual live-test checklist

The following Google behaviours cannot be fully proven with `wiremock`. Each must be verified once against a real Google Drive account (manual, optional per technical-spec.md 6.4). Record the result in the commit message or a development log.

| # | Behaviour | How to verify |
| --- | --- | --- |
| 1 | Daily upload cap returns 403 with reason `userRateLimitExceeded` (same reason as short-term rate limits) | Exhaust the daily cap on a test account or inspect field reports; confirm the 403 reason string |
| 2 | Zero-length upload finalization | Upload a 0-byte file via the resumable protocol; confirm that a `Content-Length: 0` PUT to the session URI returns a valid file resource with `size: "0"` |
| 3 | 308 with Range header after a partial piece | Start a resumable upload, send one piece, interrupt; query the session URI and confirm 308 with `Range: bytes=0-N` where N+1 equals the confirmed offset |
| 4 | 404 on an expired resumable session | Start a resumable upload, wait for session expiry (~1 week) or use a stale session URI; confirm the status query returns 404 |
| 5 | `about.get` returns `emailAddress`, `displayName` and `permissionId` under `drive.file` scope | Call `about.get?fields=user(emailAddress,displayName,permissionId)` with a `drive.file` token; confirm which fields are present |
| 6 | `prompt=consent` forces a `refresh_token` in the response | Run the full OAuth flow with `prompt=consent`; confirm the token response contains `refresh_token` |
| 7 | Trashed folder behaviour under `drive.file` | Trash the managed folder; call `files.list` with a `q` that matches the folder name; confirm the trashed folder appears with `trashed: true` |
| 8 | Untrash via `files.update` with `trashed=false` | Trash a folder; call `files.update` with `trashed=false`; confirm the folder reappears untrashed |

---

## 15. Decision log

| Topic | Decision | Source |
| --- | --- | --- |
| Crate responsibility | Google Drive implementation of ProviderFactory, StorageProvider, UploadSession and DownloadBody | technical-spec.md 3.1, 6.1, 6.3 |
| Workspace edges | Depends on provider-api and oauth-kit; app constructs the factory | technical-spec.md 3.1, 3.2 |
| OAuth scope and flow | `drive.file`, installed-app, system browser, loopback redirect, PKCE S256, `access_type=offline`, `prompt=consent` | technical-spec.md 6.3 |
| Permanent client id | Embedded constant; overridable for testing | technical-spec.md 6.3 |
| Credential blob | Version-prefixed CBOR carrying only the refresh token; no access token, no URLs | technical-spec.md 6.3, 7.7; default, not overruled |
| Session token | Version-prefixed CBOR carrying the session URI and total size; the total size is required to resume with the contract's piece and finish rules | user decision during implementation |
| Access token lifecycle | In-memory only; proactive refresh 60 s before expiry; single-flight refresh then retry once on 401; refresh lock per provider (per account), not per factory | technical-spec.md 7.7; default, not overruled |
| 401 mid-send_piece | Provider does single-flight refresh, returns provider.transient; core re-queries offset and resends | default, not overruled |
| Refresh network error | provider.transient | default, not overruled |
| Token response without refresh_token | Authorize error: provider.internal | technical-spec.md 6.3 (implied by `access_type=offline` + `prompt=consent`) |
| Display identifier | Fallback chain: emailAddress → displayName → permissionId; all three absent → provider.internal | default, not overruled |
| Quota mapping | `limit` absent → Unlimited; `storageQuota` missing → Unknown; pooled org storage reports org-wide figures | technical-spec.md 6.3 |
| Error mapping | Section 7.1 table; 403 on delete mapped to delete.not_found with warn log | technical-spec.md 6.3; default, not overruled |
| Daily-cap escalation | Per-account counter ≥ 3 AND streak ≥ 30 minutes → daily_limit with 1-hour retry-after; re-escalates if cap still hit; resets on successful upload. The shared-drive file limit is a non-retryable `provider.quota_exceeded` | default, not overruled |
| Managed folder | Default name `Unifs` with subfolders Data, Vault, Recovery; configurable; earliest-wins for duplicates; losers left in place | technical-spec.md 6.3, 16 item 15 |
| Trashed encounters | Folders and objects alike are untrashed on encounter with a warn log; stat, find_by_name and list_page never return or omit them as not_found; untrash failure → provider.transient | default, not overruled |
| q-string escaping | Backslash and single quote are backslash-escaped inside single-quoted literals; the entire q value is URL-encoded | default, not overruled |
| 308 Range parsing | `bytes=0-N` → offset N+1; absent header → 0; other form → session_missing | default, not overruled |
| Zero-length upload | Begin then finish with Content-Length 0 PUT and no body | default, not overruled |
| Piece alignment | 262144 bytes, constant for Drive | technical-spec.md 6.3 |
| Permanent delete | `files.delete`, not trash | technical-spec.md 6.3 |
| Tracing | One span per request_id; session URIs never logged | technical-spec.md 4.4; default, not overruled |
| HTTP timeouts | Idle/read timeout for streams (configurable); no total timeout; named consent timeout passed to oauth-kit | default, not overruled |
| External crates | reqwest, serde, serde_json, ciborium, url, zeroize, thiserror, tracing, tokio; dev: wiremock, proptest, support test-util | technical-spec.md 3.3 |
| Coverage floor | 100 % on pure helpers and error mapping; 85 % overall | technical-spec.md 14 |
| Contract suite | Not duplicated here; lives in unifs-testkit | technical-spec.md 6.4 |
| Manual live-test checklist | Eight behaviours verified against a real Drive account | technical-spec.md 6.4 |
| Test organization | 19 ordered micro-features; integration tests use wiremock; one localhost test with a generous deadline for the default loopback adapter | default, not overruled |
