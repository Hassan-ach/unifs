# Transport, retries and quota

## What it is

The transport moves stored bytes between Unifs and a cloud provider. A file is divided into parts, and each part travels through its own resumable provider session as a sequence of pieces. The transport also turns every failed provider call into one of four decisions: retry after a delay, wait for a provider-supplied delay, fail, or ask the user.

```mermaid
flowchart TD
    F["file"] --> P["parts<br/>one object, one session each"]
    P --> S["resumable provider session"]
    S --> PC["pieces<br/>send_piece"]
    D["failed provider call"] --> D1["retry after delay"]
    D --> D2["wait provider delay"]
    D --> D3["fail"]
    D --> D4["ask the user"]
```

## Why the project uses it

A single file can span several accounts, and each provider imposes its own rules: resumable sessions, a fixed piece alignment, a specific status for a full drive, a `Retry-After` header, a daily upload ban. Keeping those rules in one layer keeps placement, the vault and the UI free of HTTP details. The retry decision is a pure function of the error kind, the attempt number and the policy, so it can be tested without a network or a clock.

```mermaid
flowchart TD
    A["provider rules"] --> B["one transport layer"]
    B --> C["placement, vault, UI free of HTTP"]
    D["error kind, attempt, policy"] --> E["pure retry decision"]
    E --> F["tested without network or clock"]
```

## How it works in Unifs

### Part, piece, chunk

| Unit | Meaning | Size | Decided by |
| --- | --- | --- | --- |
| Part | Contiguous stored byte range on one account; one provider object; one upload session | Any length the account can hold | [Placement](placement.md) |
| Piece | Bytes carried by one `send_piece` call | `min(remaining, aligned piece size)` | `transport.piece_size`, rounded down to the provider alignment |
| Chunk | Bytes carried by one `read_chunk` call on download | `min(transport.piece_size, 16 MiB)` | `app` |

Defaults from `AppConfig::defaults` ([support](../crates/support.md)):

| Key | Default | Effect |
| --- | --- | --- |
| `transport.piece_size` | `8388608` (8 MiB) | Upload piece size and download chunk size |
| `transport.concurrency_per_account` | `3` | Configured per-account concurrency bound; no scheduler reads it today |
| `transport.max_retries` | `5` | Retries per provider call, not counting the first attempt |
| `transport.backoff_base` | `500` ms | First retry bound |
| `transport.backoff_cap` | `60000` ms | Upper bound for a computed retry |
| `placement.headroom` | `104857600` (100 MiB) | Free space kept out of placement |

Google Drive reports a piece alignment of `262144` bytes (256 KiB) in [`GDRIVE_PIECE_ALIGNMENT`](../api/provider_gdrive/constant.GDRIVE_PIECE_ALIGNMENT.html). The default 8 MiB piece is exactly 32 times the Drive alignment. The effective piece size is computed when streaming starts: `aligned_piece_size` divides the configured size by the alignment and truncates. A configured piece size below the alignment yields zero and fails with `storage.transfer.piece_rule`; it is never rounded up.

A part's last piece may be shorter than the piece size and need not be aligned. [`piece_accepted`](../api/provider_api/fn.piece_accepted.html) enforces this: every piece except the one that ends at the part end must be a multiple of the alignment.

### Upload path

1. Resolve the part's provider from [`Providers`](../api/storage/struct.Providers.html). A missing account fails with `storage.provider.missing`.
2. Call `ensure_location(Data)`; the call is retried.
3. Call `begin_upload(location, name, part.byte_length, mime)`; also retried. The session, object name and token are written to the journal as `BeginPart`.
4. Fill a buffer of `min(part.byte_length - offset, aligned)` stored bytes. While filling, the bytes are fed to three BLAKE3/MD5 hashers (see [integrity verification](integrity.md)).
5. Check `piece_accepted(alignment, part_length, offset, piece_length)`, call `send_piece(offset, piece, cancel)`, and require the confirmed offset to equal `offset + piece_length`. A different value is `storage.transfer.offset`.
6. Persist the journal on every confirmed piece: `confirmed_offset`, then save. Emit upload progress over stored bytes.
7. On a piece error, ask [`plan_retry`](../api/storage/fn.plan_retry.html). If it says retry, read `session.confirmed_offset()` and continue from there; the bytes already accepted are not resent.
8. After the last piece, call `session.finish()` and compare the returned object with the bytes sent (`verify_uploaded_part`). For Google Drive this compares the size and the provider's MD5.

`ensure_location`, `begin_upload`, `send_piece`, `delete_object`, `stat`, `open_download` and `read_chunk` are wrapped in retry loops. `session.finish()` and `confirmed_offset()` are not.

The diagram shows one part's upload loop: each piece is sent, confirmed and saved, and a failed piece either restarts from the provider's confirmed offset or ends the upload.

```mermaid
flowchart TD
    A["part byte range"] --> B["begin_upload session"]
    B --> C["send_piece"]
    C --> D{"confirmed == end?"}
    D -- yes --> E["save confirmed_offset"]
    E --> F{"part complete?"}
    F -- no --> C
    F -- yes --> G["finish and verify"]
    C -- error --> H{"plan_retry"}
    H -- "Retry or Wait" --> I["read confirmed_offset"]
    H -- "Fail or UserActionRequired" --> J["return error"]
    I --> C
```

### Retry decision

[`retry_decision`](../api/support/fn.retry_decision.html) is pure and reads only the error kind, the zero-based attempt, an optional retry-after value and the policy ([`RetryPolicy`](../api/support/struct.RetryPolicy.html)).

```mermaid
flowchart TD
    A["error kind, attempt, retry-after"] --> B{"attempt below max_retries?"}
    B -- no --> F["Fail, or UserActionRequired"]
    B -- yes --> C{"kind"}
    C -- "Transient or RateLimited" --> R["Retry with a jittered delay"]
    C -- "QuotaExceeded with retry-after" --> W["Wait the provider delay"]
    C -- "QuotaExceeded without" --> F
    C -- "AuthExpired or UserActionRequired" --> U["UserActionRequired"]
    C -- "NotFound, Integrity, Conflict, Bug" --> F
```

| Error kind | Below `max_retries` | At the limit or above |
| --- | --- | --- |
| `Transient` | `Retry` with a jittered delay | `Fail` |
| `RateLimited` | `Retry` with a jittered delay | `Fail` |
| `QuotaExceeded` with a retry-after | `Wait` with the provider value | `Fail` |
| `QuotaExceeded` without a retry-after | `Fail` | `Fail` |
| `AuthExpired`, `UserActionRequired` | `UserActionRequired` | `UserActionRequired` |
| `NotFound`, `Integrity`, `Conflict`, `Bug` | `Fail` | `Fail` |

A `Retry` delay is uniform in `0..=min(backoff_base * 2^attempt, backoff_cap)`. With the defaults the bounds are 500, 1000, 2000, 4000 and 8000 ms for attempts 0 to 4. A `Wait` keeps the provider's value unchanged and is not jittered. The counter is per call and resets to zero after a successful piece.

### Who waits

`storage` never sleeps. `plan_retry` passes the delay to [`RetryControl::before_retry`](../api/storage/trait.RetryControl.html). The production implementation, `CancelRetry`, checks the cancel flag and ignores the delay (`crates/app/src/storage_adapters/mod.rs:50`). A retry in the current binary therefore follows immediately, including a `Wait` produced by a quota error.

### Google Drive error mapping

`map_drive_error_with_retry` maps HTTP answers to provider errors ([provider-gdrive](../crates/provider-gdrive.md)):

| Answer | Error | Kind |
| --- | --- | --- |
| `401` | `provider.auth.expired` | `AuthExpired` |
| `403` reason `insufficientPermissions` or `forbidden` | Not-found error per operation; `internal` for other upload calls | `NotFound` or `Bug` |
| `403` reason `userRateLimitExceeded` or `rateLimitExceeded` | `provider.rate_limited` with the header value | `RateLimited` |
| `403` reason `storageQuotaExceeded` | `provider.quota_exceeded` without a retry-after | `QuotaExceeded` |
| `403` reason `dailyLimitExceeded` | `provider.daily_limit` with the header value or 1 hour | `QuotaExceeded` |
| `403` reason `teamDriveFileLimitExceeded` | `provider.quota_exceeded` | `QuotaExceeded` |
| `404` | Operation-specific not-found | `NotFound` |
| `408`, any `5xx`, network failure | `provider.transient` | `Transient` |
| `429` | `provider.rate_limited` with the header value | `RateLimited` |
| Other | `provider.internal` | `Bug` |

A `401` during `send_piece` refreshes the access token and returns `provider.transient`, so the retry loop resends the piece with the new token.

The upload rate limiter escalates repeated throttling. Three consecutive rate-limited uploads whose streak is at least 30 minutes old turn the next rate-limit answer into `provider.daily_limit` with a 1-hour retry-after. One successful upload resets the counter.

### Quota

`map_quota` reads Drive's `storageQuota` object: `usage` is the used byte count, `limit` present and numeric means `Finite`, a null or missing `limit` means `Unlimited` when `usage` parses, and an unparseable `limit` means `Unknown`. `app` converts that into placement capacity: `Finite` gives `total - used`, `Unlimited` gives `u64::MAX`, `Unknown` gives zero.

Only `QuotaExceeded` consumes a retry-after value; `RateLimited` ignores it. This matters because a `429` with `Retry-After: 60` is retried with the jittered backoff, not after 60 seconds, and Drive's `storageQuotaExceeded` carries no retry-after at all, so it fails immediately.

### Download path

1. `stat` every part (retried) and compare size, provider checksum and modification time with the stored [`PartRecord`](../api/types/struct.PartRecord.html).
2. Open each part (retried) and read chunks of `min(transport.piece_size, 16 MiB)` (each read retried). `validate_chunk_size` rejects zero and values above `DOWNLOAD_CHUNK_MAX` (16 MiB).
3. A part that ends before its recorded length is a `DownloadShort` flag, not a retry.
4. A range request first fetches the container header prefix, then only the covering ranges.

## Where it lives in the code

| Area | Path |
| --- | --- |
| Piece sizing, send loop, rollback | `crates/storage/src/upload/pieces.rs` |
| Part loop, per-part session, finish | `crates/storage/src/upload/orchestration.rs` |
| Encoded feed and buffer filling | `crates/storage/src/upload/feed.rs` |
| Retry decision wrapper | `crates/storage/src/ports.rs` |
| Progress, flags, retry port | `crates/storage/src/event.rs` |
| Download stream and retries | `crates/storage/src/download/` |
| Retry policy and jitter | `crates/support/src/retry.rs` ([support](../crates/support.md)) |
| Provider error catalog and piece rules | `crates/provider-api/src/error.rs`, `crates/provider-api/src/rules.rs` ([provider-api](../crates/provider-api.md)) |
| Drive session, status parsing, rate limiter, quota | `crates/provider-gdrive/src/upload.rs`, `download.rs`, `error_map.rs`, `rate_limit.rs`, `quota.rs`, `range.rs`, `config.rs` ([provider-gdrive](../crates/provider-gdrive.md)) |
| Ports implementation, quota-to-capacity, cancel check | `crates/app/src/storage_adapters/mod.rs` ([app](../crates/app.md)) |
| Upload and download commands, configured sizes | `crates/app/src/files/upload.rs`, `crates/app/src/files/download.rs` |
| Defaults and ranges | `crates/support/src/config/mod.rs`, `config.toml.example` ([configuration](configuration.md)) |

```mermaid
flowchart TD
    SU["support<br/>RetryPolicy and jitter"] --> ST["storage<br/>upload, download, retry wrapper"]
    PA["provider-api<br/>error kinds, piece rules"] --> ST
    PA --> PG["provider-gdrive<br/>session, errors, rate limit, quota"]
    ST --> AP["app<br/>RetryControl, quota to capacity"]
    AP --> CM["app commands<br/>upload, download"]
```

## Rules and invariants

- One part is one provider object and one upload session. A part never continues into a second object.
- Stored bytes, not plaintext, are hashed, counted and sent.
- The provider's confirmed offset must equal the end of the piece just sent. A different value is a `Bug`-kind error, not a retry.
- A piece that does not end at the part end must be a multiple of the provider alignment.
- The effective piece size is never zero and never below the alignment.
- Retries stop at `transport.max_retries` per call. The piece counter resets only after a confirmed piece.
- Only `QuotaExceeded` turns a provider retry-after into a `Wait`.
- The download chunk size is always between 1 and 16 MiB.
- The transport reads no configuration file and opens no socket itself. Providers, clock, randomness, journal and retry control arrive as ports.

```mermaid
flowchart TD
    A["configured piece_size"] --> B["divide by provider alignment, truncate"]
    B --> C{"result zero?"}
    C -- yes --> X["storage.transfer.piece_rule"]
    C -- no --> D["aligned piece size"]
    D --> E["send_piece"]
    E --> F{"confirmed == offset + sent?"}
    F -- no --> G["storage.transfer.offset"]
    F -- yes --> H["journal and progress"]
```

## Limitations and trade-offs

- **The computed delay is not used by the app.** `CancelRetry` ignores the delay argument, so retries are immediate. The backoff policy exists and is tested, but it currently protects nothing in the real binary.
- **`RateLimited` ignores `Retry-After`.** `retry_decision` reads the value only for `QuotaExceeded` (`crates/support/src/retry.rs:64`). Drive's rate-limit header is parsed, attached to the error, and then unused.
- **Only the numeric form of `Retry-After` is parsed.** An RFC 7231 HTTP-date is dropped (`crates/provider-gdrive/src/error_map.rs:46`; tracked as `KNOWN-05` in `issues/code-quality.md`). The same mapping passes no retry-after for `storageQuotaExceeded` (`crates/provider-gdrive/src/error_map.rs:83`).
- **Transfers are sequential.** Parts run in plan order and pieces run one at a time; `transport.concurrency_per_account` is parsed and validated but no scheduler reads it. A slow round trip therefore limits throughput.
- **Every download part is stat'ed, even for a small range.** The metadata pass covers all parts before the window path runs.
- **A quota reading is a snapshot.** `account_spaces` calls `account_info` once per active account with no retry. A transient failure aborts the upload before any byte moves; a quota that changes afterwards is not noticed until the provider rejects a piece.
- **Vault and recovery objects bypass this pipeline.** `sync::upload_object` sends the whole object in one piece with no retry wrapper; their integrity comes from the container format, not from these checks.

```mermaid
flowchart TD
    A["transport"] --> B["wrapped calls<br/>upload, download, stat, delete"]
    A --> C["not wrapped<br/>finish, confirmed_offset"]
    A --> D["not applied<br/>vault and recovery objects"]
    A --> E["delay ignored<br/>CancelRetry"]
    A --> F["no concurrency<br/>sequential pieces"]
```
