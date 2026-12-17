# provider-api

## Purpose

`provider-api` is the contract between the core and one cloud provider. It defines the traits a provider implements, the traits the core hands to a provider, the value types exchanged across the boundary, and the pure rules both sides must apply. The boundary is described in [provider abstraction](../concepts/provider-abstraction.md).

It implements no provider and performs no I/O. It has no clock, network, filesystem or credential store of its own; a provider receives what it needs through `AuthHost` and `support::Clock`.

```mermaid
flowchart LR
    CORE["core"] -->|"implements AuthHost"| P["provider-api contract"]
    P -->|"ProviderFactory / StorageProvider"| PROV["provider implementation"]
    P --> V["value types + pure rules"]
    PROV -.-> G["provider-gdrive"]
    PROV -.-> L["provider-local"]
    P -.->|"not here"| X["no I/O, clock, network or credential store"]
```

## Position in the workspace

The crate depends on [`types`](types.md) for provider ids, object ids, timestamps, hashes and `ErrorKind`, and on [`support`](support.md) for `Clock` and `ErrorKindOf`. It also uses `thiserror` and `zeroize`.

The crate is consumed by:

- [`provider-gdrive`](provider-gdrive.md) and [`provider-local`](provider-local.md), which implement the traits.
- [`storage`](storage.md), which drives uploads and downloads through `StorageProvider` and enforces `piece_accepted`.
- [`sync`](sync.md), which selects and compares provider objects.
- [`app`](app.md), which names providers in runtime state and maps provider errors with `error_kind_of`.
- [`testkit`](testkit.md), whose contract suite runs against any `StorageProvider`.
- [`daemon`](daemon.md) indirectly, by enabling `app`'s `dev-local-provider` feature, whose bootstrap stores a locally built `ProviderFactory` (`crates/app/src/bootstrap.rs`).

The dependency direction is one-way. `scripts/check-dependency-rules.sh` classifies `provider-api` as an engine crate, so it must not depend on `provider-gdrive` or `provider-local`, and no engine crate may depend on a provider implementation. The contract therefore stays independent of every implementation.

```mermaid
flowchart LR
    PA["provider-api"]
    PA --> G["provider-gdrive / provider-local: implement"]
    PA --> S["storage: uploads, downloads, piece_accepted"]
    PA --> Y["sync: select and compare objects"]
    PA --> A["app: runtime state, error_kind_of"]
    PA --> T["testkit: contract suite"]
    D["daemon"] -.->|"dev-local-provider"| A
```

<!-- dependency-graph -->

## Dependency graph

Direct workspace dependencies and dependents, read from the Cargo manifests.

```mermaid
flowchart LR
    support --> provider_api
    types --> provider_api
    provider_api --> app
    provider_api --> provider_gdrive
    provider_api --> provider_local
    provider_api --> storage
    provider_api --> sync
    provider_api --> testkit
    app["app"]
    provider_api["provider-api"]
    provider_gdrive["provider-gdrive"]
    provider_local["provider-local"]
    storage["storage"]
    support["support"]
    sync["sync"]
    testkit["testkit"]
    types["types"]
```

## Main types and traits

| Name | Rustdoc link | Role |
| --- | --- | --- |
| `ProviderFactory` | [trait.ProviderFactory.html](../api/provider_api/trait.ProviderFactory.html) | Creates a provider from interactive sign-in or from stored credentials. |
| `StorageProvider` | [trait.StorageProvider.html](../api/provider_api/trait.StorageProvider.html) | All object operations for one authorized account. |
| `AuthHost` | [trait.AuthHost.html](../api/provider_api/trait.AuthHost.html) | What the core offers during sign-in: open a URL, a cancel flag, a clock. |
| `UploadSession` | [trait.UploadSession.html](../api/provider_api/trait.UploadSession.html) | One resumable upload: token, confirmed offset, send a piece, finish. |
| `DownloadBody` | [trait.DownloadBody.html](../api/provider_api/trait.DownloadBody.html) | Sequential reads of one download plan. |
| `CancelFlag` | [struct.CancelFlag.html](../api/provider_api/struct.CancelFlag.html) | Cloneable shared flag that asks an operation to stop. |
| `CredentialUpdate` | [trait.CredentialUpdate.html](../api/provider_api/trait.CredentialUpdate.html) | Callback that receives refreshed credential bytes during restore. |
| `ProviderFuture` | [type.ProviderFuture.html](../api/provider_api/type.ProviderFuture.html) | Boxed, `Send`, borrowed future returned by every asynchronous method. |
| `ConnectedAccount` | [struct.ConnectedAccount.html](../api/provider_api/struct.ConnectedAccount.html) | Result of authorize: display identifier, credentials, provider. |
| `AccountInfo` | [struct.AccountInfo.html](../api/provider_api/struct.AccountInfo.html) | Display identifier and current quota. |
| `LocationKind` | [enum.LocationKind.html](../api/provider_api/enum.LocationKind.html) | Selects the data, vault or recovery location. |
| `Capabilities` | [struct.Capabilities.html](../api/provider_api/struct.Capabilities.html) | Piece alignment, checksum algorithm, range-read support. |
| `ObjectInfo` | [struct.ObjectInfo.html](../api/provider_api/struct.ObjectInfo.html) | Provider metadata for one object. |
| `ObjectName` | [struct.ObjectName.html](../api/provider_api/struct.ObjectName.html) | Validated object name bytes. |
| `MimeType` | [struct.MimeType.html](../api/provider_api/struct.MimeType.html) | Validated MIME type bytes. |
| `BrowserUrl` | [struct.BrowserUrl.html](../api/provider_api/struct.BrowserUrl.html) | Validated URL for the system browser; redacted in `Debug`. |
| `DisplayIdentifier` | [struct.DisplayIdentifier.html](../api/provider_api/struct.DisplayIdentifier.html) | Account label; redacted in `Debug`. |
| `Credentials` | [struct.Credentials.html](../api/provider_api/struct.Credentials.html) | Opaque, zeroizing credential bytes. |
| `UploadToken` | [struct.UploadToken.html](../api/provider_api/struct.UploadToken.html) | Opaque, zeroizing upload-session token. |
| `PageRequest` | [struct.PageRequest.html](../api/provider_api/struct.PageRequest.html) | Page size and optional continuation token. |
| `ListPage` | [struct.ListPage.html](../api/provider_api/struct.ListPage.html) | Items of one page plus the next token. |
| `ByteRange` | [struct.ByteRange.html](../api/provider_api/struct.ByteRange.html) | Start offset and maximum length for a download. |
| `DownloadPlan` | [enum.DownloadPlan.html](../api/provider_api/enum.DownloadPlan.html) | Whole-or-part window the body must deliver, or nothing. |
| `QuotaState` | [enum.QuotaState.html](../api/provider_api/enum.QuotaState.html) | Finite, unlimited or unknown quota. |
| `Error` | [struct.Error.html](../api/provider_api/struct.Error.html) | Closed provider error with a stable code and kind. |
| `ErrorContext` | [struct.ErrorContext.html](../api/provider_api/struct.ErrorContext.html) | Code, detail token and numeric fields of an error. |
| `error_kind_of` | [fn.error_kind_of.html](../api/provider_api/fn.error_kind_of.html) | Maps a provider error to `types::ErrorKind`. |
| `retry_after_ms` | [fn.retry_after_ms.html](../api/provider_api/fn.retry_after_ms.html) | Returns the delay an error carries, if any. |
| `piece_accepted` | [fn.piece_accepted.html](../api/provider_api/fn.piece_accepted.html) | Checks one upload piece against the alignment rules. |
| `confirmed_offset_accepted` | [fn.confirmed_offset_accepted.html](../api/provider_api/fn.confirmed_offset_accepted.html) | Checks an offset a provider reports as confirmed. |
| `download_plan` | [fn.download_plan.html](../api/provider_api/fn.download_plan.html) | Turns capabilities and a requested range into a `DownloadPlan`. |
| `validate_chunk_size` | [fn.validate_chunk_size.html](../api/provider_api/fn.validate_chunk_size.html) | Bounds one `read_chunk` request. |
| `earliest_objects` | [fn.earliest_objects.html](../api/provider_api/fn.earliest_objects.html) | Returns every object that shares the earliest creation time. |
| `validate_find_result` | [fn.validate_find_result.html](../api/provider_api/fn.validate_find_result.html) | Rejects an unsorted find result or a repeated object id. |
| `quota_vault_fields` | [fn.quota_vault_fields.html](../api/provider_api/fn.quota_vault_fields.html) | Maps `QuotaState` to the `(total, used)` pair stored on the vault account. |
| `validate_object_name` | [fn.validate_object_name.html](../api/provider_api/fn.validate_object_name.html) | Builds an `ObjectName` or returns `provider.object_name.invalid`. |
| `validate_mime_type` | [fn.validate_mime_type.html](../api/provider_api/fn.validate_mime_type.html) | Builds a `MimeType` or returns `provider.mime_type.invalid`. |
| `validate_browser_url` | [fn.validate_browser_url.html](../api/provider_api/fn.validate_browser_url.html) | Accepts `https` or loopback `http` only. |
| `validate_display_identifier` | [fn.validate_display_identifier.html](../api/provider_api/fn.validate_display_identifier.html) | Accepts 1 to 320 characters. |
| `validate_capabilities` | [fn.validate_capabilities.html](../api/provider_api/fn.validate_capabilities.html) | Rejects a zero piece alignment. |
| `validate_object_info` | [fn.validate_object_info.html](../api/provider_api/fn.validate_object_info.html) | Checks id, name, timestamps and checksum of one object. |
| `validate_page_request` | [fn.validate_page_request.html](../api/provider_api/fn.validate_page_request.html) | Bounds page size and page token; drops an empty token. |
| `validate_list_page` | [fn.validate_list_page.html](../api/provider_api/fn.validate_list_page.html) | Checks page item count, ids and next token. |
| `validate_credentials` | [fn.validate_credentials.html](../api/provider_api/fn.validate_credentials.html) | Bounds credential bytes to 1 to 4096. |
| `validate_upload_token` | [fn.validate_upload_token.html](../api/provider_api/fn.validate_upload_token.html) | Bounds upload-token bytes to 1 to 8192. |

```mermaid
classDiagram
    class ProviderFactory {
        +identify() ProviderId
        +authorize(host) ConnectedAccount
        +restore(credentials) StorageProvider
        +restore_with_credential_update()
    }
    class AuthHost {
        <<trait>>
        +open_url(url)
        +cancel_flag() CancelFlag
        +clock() Clock
    }
    class StorageProvider {
        +capabilities()
        +begin_upload()
        +resume_upload()
        +open_download()
        +stat()
        +find_by_name()
        +list_page()
        +delete_object()
        +revoke()
    }
    class UploadSession {
        +token()
        +confirmed_offset()
        +send_piece()
        +finish()
    }
    class DownloadBody {
        +read_chunk()
    }
    class ConnectedAccount {
        +display_identifier
        +credentials
        +provider
    }
    class CancelFlag
    ProviderFactory --> ConnectedAccount
    ProviderFactory --> StorageProvider
    ProviderFactory ..> AuthHost
    StorageProvider ..> UploadSession
    StorageProvider ..> DownloadBody
    UploadSession ..> CancelFlag
    DownloadBody ..> CancelFlag
```

## How it works

The diagram shows the factory entries, the provider methods that hand out sessions and bodies, and where the shared cancel flag is checked.

```mermaid
flowchart LR
    Factory["ProviderFactory"]
    Host["AuthHost"]
    Account["ConnectedAccount"]
    Provider["StorageProvider"]
    Session["UploadSession"]
    Body["DownloadBody"]
    Cancel["CancelFlag"]

    Factory -->|"authorize(host)"| Host
    Factory -->|"returns"| Account
    Account -->|"provider"| Provider
    Factory -->|"restore(credentials)"| Provider
    Provider -->|"begin_upload, resume_upload"| Session
    Provider -->|"open_download"| Body
    Cancel -->|"send_piece"| Session
    Cancel -->|"read_chunk"| Body
    Cancel -->|"list_page"| Provider
```

### Authorization

1. The core implements `AuthHost`: `open_url` hands a URL to the system browser, `cancel_flag` exposes the shared `CancelFlag`, and `clock` supplies time.
2. The core calls `ProviderFactory::authorize(&host)`.
3. The provider runs its interactive flow, checks the cancel flag between steps, and returns a `ConnectedAccount`: a display identifier, the credential bytes to store, and a `Box<dyn StorageProvider>`.

The crate does not run a browser or a listener. Its trait-surface test pins the expectation on a stub: a cancelled authorize returns `provider.cancelled` without a network call.

### Restore

1. The core stores `Credentials::bytes()` and hands the same bytes back later.
2. `restore(credentials)` rebuilds a provider without interactive sign-in and must work locally; its test asserts that a restore does not touch the network.
3. `restore_with_credential_update(credentials, update)` adds an optional `CredentialUpdate`. The trait's default implementation ignores the callback and calls `restore`, so a provider implements refresh only when its credentials expire.

### Upload

1. `begin_upload(location_id, name, total_size, mime)` returns an `UploadSession` carrying its `UploadToken`.
2. `confirmed_offset()` reports the number of bytes the provider already holds; this is what makes a resume possible.
3. `send_piece(offset, piece, cancel)` requires `offset` to equal the confirmed offset and the piece to satisfy `piece_accepted`. It returns the new confirmed offset.
4. `resume_upload(token)` rebuilds a session from a stored token.
5. `finish()` consumes the boxed session, requires the confirmed offset to equal `total_size`, and returns the finished `ObjectInfo`.

`piece_accepted` checks in a fixed order: alignment must be non-zero; the piece must not be empty; `offset + length` must not overflow; the piece must not pass the declared size; every piece except the last must be a multiple of the alignment. A last piece may be short, but it must end exactly at the declared size. The rule returns `provider.upload.piece_rule` with one of the details `empty_piece`, `overflow`, `past_end` or `misaligned`; a zero alignment is reported as `provider.capabilities.alignment` instead.

`confirmed_offset_accepted` accepts `0`, an aligned middle offset, and the total size, which is always accepted even when it is not aligned. An offset past the end is `provider.upload.confirmed_offset` with `past_end`; an unaligned offset below the end is the same code with `unaligned`; a zero alignment is `provider.capabilities.alignment`.

Offset equality is a separate check and is not part of `piece_accepted`; the provider reports `provider.upload.offset_mismatch` when the caller sends at the wrong offset.

### Download

1. `open_download(object_id, range)` returns a `DownloadBody`.
2. `download_plan(capabilities, object_size, range)` chooses the plan:
   - no range: a window from `0` with length `object_size`;
   - a range when `range_reads` is false: `provider.download.range_unsupported`;
   - `max_len == 0`: `provider.download.range_empty`;
   - `start >= object_size`: `DownloadPlan::Empty`;
   - otherwise: a window at `start` with `max_len`.
3. The caller loops on `read_chunk(max_len, cancel)`. `max_len` must be `1..=DOWNLOAD_CHUNK_MAX`. An empty vector means the plan is exhausted.

The plan's `max_len` is a request, not a promise: a provider may return fewer bytes per call, and it must stop at the object end.

### Find, duplicates and listing

`find_by_name` returns every object with that name in the location, ordered by creation time, then name, then raw object id. `validate_find_result` rejects a list that is unsorted or that repeats an object id.

`earliest_objects` returns all objects that share the earliest creation time, ordered by name and then id. The core takes the first as the winner and keeps the others; nothing in this crate deletes a loser.

`validate_page_request` bounds `page_size` to 1 to 1000 and the token to 1024 bytes, and turns an empty token into `None`. `validate_list_page` checks every item, rejects more items than the requested page size, rejects repeated ids, and bounds the next token. Token identity and reuse are provider-specific and are not checked here.

### Quota

`QuotaState` has three shapes. `quota_vault_fields` maps them to the `(total_bytes, used_bytes)` pair stored on the vault account record: finite quota has both values, unlimited and unknown have no total.

## Key design decisions

**Credentials are opaque bytes.** `Credentials` is a length-checked byte buffer, not a provider-specific structure, and the crate never parses it. Token formats stay inside the provider; the core only stores, returns and wipes them.

**Futures are boxed and object-safe.** `ProviderFuture<'a, T>` is `Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'a>>` instead of `async fn` in the traits. The whole boundary passes `Box<dyn StorageProvider>`, `Box<dyn UploadSession>` and `Box<dyn DownloadBody>`, which `async fn` in a trait cannot support here.

**Cancellation is cooperative.** Cancellable methods take `&CancelFlag` and the provider decides where to check it. The crate does not wrap futures in a cancellation combinator, so a cancelled call is still an ordinary future that returns `provider.cancelled`.

**Secrets are redacted and zeroized.** `Credentials` and `UploadToken` wrap `Zeroizing<Vec<u8>>`. Their `Debug` prints `[redacted]`; `BrowserUrl` prints `[redacted]`; `DisplayIdentifier` prints `display_identifier:[redacted]`. `wipe()` zeroes the bytes of that owner only, not of its clones.

**Errors are a closed catalog.** `Error` wraps a private enum, so only the constructors in this crate can build one, and each code maps to exactly one `ErrorKind`. A source-scanning test in `crates/provider-api/tests/error_catalog.rs` fails if `Error` becomes a public enum or the context builders become public.

**Errors carry no provider text.** `ErrorContext` holds a static code, a static detail token and numbers. Credentials, URLs, object names and provider messages never appear in `Display` or `Debug`; a test renders the fixture errors and checks that.

**Rules are free functions.** Both providers, `storage`, `testkit` and the unit tests call the same `piece_accepted`, `download_plan` and validators. A provider cannot drift from the rule it is checked against, because there is only one implementation.

**Values are validated newtypes with private fields.** `ObjectName`, `MimeType`, `BrowserUrl`, `DisplayIdentifier`, `Credentials` and `UploadToken` are constructed through fallible functions. An invalid value cannot reach a provider through the safe API.

**Object names are restricted at the boundary.** `validate_object_name` accepts 1 to 255 bytes of ASCII alphanumerics, `.`, `_` and `-`. A name cannot contain a slash, a space or non-ASCII bytes, so no provider has to sanitize a path-like name.

```mermaid
flowchart LR
    R["piece_accepted / download_plan / validators"]
    G["provider-gdrive"] --> R
    L["provider-local"] --> R
    S["storage"] --> R
    T["testkit"] --> R
    U["unit tests"] --> R
    R --> N["one implementation: providers cannot drift from the rule"]
```

## Errors

The catalog defines 40 codes in `crates/provider-api/src/error.rs`. Each constructor fixes the code, the detail token and the `ErrorKind`; only `piece_rule` and `confirmed_offset` take a detail string from the caller.

| Kind | Codes (examples) | Meaning for the caller |
| --- | --- | --- |
| `Transient` | `provider.transient` | Retry the same call. |
| `RateLimited` | `provider.rate_limited` | Retry after the carried delay. |
| `AuthExpired` | `provider.auth.expired`, `provider.credentials.rejected` | Re-authorize or refresh credentials. |
| `QuotaExceeded` | `provider.quota_exceeded`, `provider.daily_limit` | Stop writing until space or time is available. |
| `NotFound` | `provider.stat.not_found`, `provider.delete.not_found`, `provider.download.not_found`, `provider.location.not_found`, `provider.upload.session_missing` | The object or session no longer exists. |
| `Integrity` | length, name, MIME, timestamp and checksum failures; `provider.download.short` | The data or value is wrong. |
| `UserActionRequired` | `provider.cancelled`, `provider.authorize.browser_failed` | A person must act or the call was cancelled. |
| `Bug` | rule violations such as `provider.upload.piece_rule`, `provider.list.duplicate_id`, `provider.find.unsorted` | A provider broke the contract. |

No catalog code maps to `Conflict`; a test checks that over the fixture set.

Callers handle errors through three accessors: `code()` for the UI catalog, `error_kind_of()` for retry and state decisions, and `retry_after_ms()` for backoff. Only `provider.rate_limited`, `provider.quota_exceeded` and `provider.daily_limit` carry a delay; `retry_after_ms` returns `None` for every other code.

`app::Error::kind` and `storage::Error::kind` delegate their `Provider` variants to `provider_api::error_kind_of`. `ui-nsh` maps `provider.internal` to a sentence and other provider codes to the kind hint plus the code.

`Error::piece_rule` and `Error::confirmed_offset` take a caller-supplied `&'static str` detail, so a provider can add its own detail token for diagnostics. The fixture only covers the tokens produced by this crate.

```mermaid
flowchart LR
    E["40 catalog codes"] --> K["each code maps to exactly one ErrorKind"]
    K --> R["Transient / RateLimited / QuotaExceeded: retry or wait"]
    K --> H["AuthExpired / NotFound / UserActionRequired: refresh, re-authorize or ask the user"]
    K --> F["Integrity / Bug: do not retry"]
    K --> D["retry_after_ms: only rate_limited, quota_exceeded, daily_limit"]
```

## Configuration and features

The crate has no Cargo features, no runtime configuration and no environment variables.

Limits are compile-time constants:

| Constant | Value | Where |
| --- | --- | --- |
| `OBJECT_NAME_MAX_LEN` | 255 bytes | `crates/provider-api/src/values.rs` |
| `MIME_TYPE_MAX_LEN` | 255 bytes | `crates/provider-api/src/values.rs` |
| `BROWSER_URL_MAX_LEN` | 4096 bytes | `crates/provider-api/src/values.rs` |
| `DISPLAY_IDENTIFIER_MAX_CHARS` | 320 characters | `crates/provider-api/src/values.rs` |
| `PAGE_SIZE_MAX` | 1000 items | `crates/provider-api/src/values.rs` |
| `PAGE_TOKEN_MAX_LEN` | 1024 bytes | `crates/provider-api/src/values.rs` |
| `DOWNLOAD_CHUNK_MAX` | 16 777 216 bytes (16 MiB) | `crates/provider-api/src/values.rs` |
| `CREDENTIALS_MAX_LEN` | 4096 bytes | `crates/provider-api/src/secrets.rs` |
| `UPLOAD_TOKEN_MAX_LEN` | 8192 bytes | `crates/provider-api/src/secrets.rs` |

These limits are fixed for every provider. Alignment and range support are reported per provider through `Capabilities`; the checksum algorithm is fixed to MD5.

```mermaid
flowchart LR
    O["OBJECT_NAME_MAX_LEN 255"] --> ON["ObjectName"]
    M["MIME_TYPE_MAX_LEN 255"] --> MT["MimeType"]
    B["BROWSER_URL_MAX_LEN 4096"] --> BU["BrowserUrl"]
    DI["DISPLAY_IDENTIFIER_MAX_CHARS 320"] --> DIN["DisplayIdentifier"]
    P["PAGE_SIZE_MAX 1000 / PAGE_TOKEN_MAX_LEN 1024"] --> PR["PageRequest / ListPage"]
    C["DOWNLOAD_CHUNK_MAX 16 MiB"] --> RC["read_chunk"]
    S["CREDENTIALS_MAX_LEN 4096 / UPLOAD_TOKEN_MAX_LEN 8192"] --> CS["Credentials / UploadToken"]
```

## Testing

Run the crate's tests with:

```sh
cargo nextest run -p provider-api
```

The crate has 11 integration test files under `crates/provider-api/tests`. They need no provider and no I/O.

- Table tests. `tests/piece_rule.rs`, `tests/quota_mapping.rs`, `tests/earliest_and_find_order.rs` and `tests/error_catalog.rs` read pipe-separated fixtures from `tests/fixtures/` and compare against known answers. `piece_rule.rs` also asserts the row count so a fixture cannot silently shrink.
- Property tests. `tests/piece_rule_properties.rs` uses `proptest` to check that every accepted piece satisfies its invariants and that the reported detail is the first failing check.
- Trait surface. `tests/trait_surface.rs` implements every trait with stubs and polls the boxed futures with `Waker::noop`. The stubs must resolve on the first poll; the helper does not drive a waker.
- Source invariants. `tests/error_catalog.rs` includes `crates/provider-api/src/error.rs` as text and asserts that `Error` is not a public enum, that context builders stay private, and that no location kind is stored in an error.

```mermaid
flowchart LR
    T["11 integration test files, no provider, no I/O"]
    T --> TB["table tests: piece_rule, quota_mapping, earliest_and_find_order, error_catalog"]
    T --> PR["property tests: piece_rule_properties"]
    T --> TS["trait_surface: stubs, Waker::noop, first poll"]
    T --> SI["source invariants: Error not a public enum, builders private"]
    F["tests/fixtures/"] --> TB
```

## Gotchas

- `ProviderFuture` borrows its arguments. The lifetime is part of the type, so a session, a flag or a name must outlive the future that uses it.
- `UploadSession::finish` takes `self: Box<Self>`. It consumes the session and cannot be called through `&mut`; a caller that needs to retry must resume from the token instead.
- `confirmed_offset_accepted` always accepts an offset equal to `total_size`, even when the total is not aligned. Only the short final piece gets that exemption in `piece_accepted`.
- `piece_accepted` does not check the offset against the confirmed offset. That is `provider.upload.offset_mismatch`, and the provider produces it.
- A zero-length object is valid. `download_plan` with no range returns a window of length `0`, and the body then returns an empty vector on the first read.
- `download_plan` returns `Empty` when `start >= object_size`, but checks `max_len == 0` first. A request with `start` past the end and `max_len == 0` is `provider.download.range_empty`, not an empty success.
- `earliest_objects` compares only `created_at`. Two parsed timestamps compare by milliseconds; if either side is unparsed, both compare by their raw strings. The returned tie set is ordered by name, then id.
- `validate_find_result` requires strictly increasing keys. Because the key ends in the object id and duplicate ids are rejected, equal keys cannot occur.
- `DisplayIdentifier` counts characters, not bytes, so a 320-character non-ASCII identifier can be longer than 320 bytes. Every other length limit is a byte limit: names, MIME types, URLs, page tokens, credentials and upload tokens.
- `validate_browser_url` accepts the bare string `https://` and accepts loopback `http` only for `127.0.0.1` and `localhost` followed by end of string or one of `/ : ? #`.
- `validate_mime_type` accepts any printable ASCII except space, requires exactly one `/`, and requires at least one byte on each side. `text/pl@in` is accepted.
- `validate_object_info` accepts only an MD5 checksum with a 16-byte digest. Any other algorithm or length is `provider.checksum.invalid`, so a provider that gains a second checksum algorithm must change this crate first.
- The catalog has 40 codes, but `tests/fixtures/error_kinds.txt` has 39 rows and omits `provider.daily_limit` (`crates/provider-api/src/error.rs:156`). The count assertion at `crates/provider-api/tests/error_catalog.rs:117` therefore does not cover that code, although `provider-gdrive` emits it. `ui-nsh` shows the kind hint plus the code.
- The crate re-exports `support::Clock` and several `types` items. Their rustdoc pages appear under both crates, but their definitions and invariants belong to those crates.

```mermaid
flowchart LR
    A["ProviderFuture borrows its arguments"] --> A1["session, flag and name must outlive the future"]
    B["finish takes Box Self"] --> B1["retry means resume from the token"]
    C["confirmed_offset_accepted accepts total_size"] --> C1["an unaligned final total is fine there only"]
    D["download_plan checks max_len == 0 first"] --> D1["past end + zero length is range_empty, not Empty"]
    E["DisplayIdentifier counts characters"] --> E1["320 non-ASCII chars can exceed 320 bytes"]
```
