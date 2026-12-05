# Error model

## What it is

Every failure that reaches the UI carries three things: a stable dotted code, one of nine shared error kinds, and a context with optional safe fields. Each crate defines its own error type that exposes a code and a kind. `app` converts any of them into `protocol::ErrorDto` for the bus, and `ui-gpui` turns the code and kind into one fixed user sentence.

## Why the project uses it

- The UI cannot link the engine crates, so it cannot match on their error enums. A code string plus a kind is the only information that can cross the boundary.
- Retry logic needs a classification, not a crate-specific variant. `storage` decides whether to retry from the kind and the optional delay.
- Codes are stable identifiers for logs, tests and support. They do not change when messages are reworded.
- Provider and system text must not become the message. Engine and provider failures are translated to a fixed sentence instead of forwarding server or OS text.
- Tests can pin behavior per code. Fixtures assert code and kind pairs, and the catalog tests assert that every known code has a message.

## How it works in Unifs

### The nine error kinds

`types::ErrorKind` is the shared classification. It serializes as PascalCase, so the wire spelling is the variant name.

| Kind | Meaning | Retry decision | UI fallback |
| --- | --- | --- | --- |
| `Transient` | Temporary failure: network, I/O, a provider hiccup. | Retry below the attempt limit, then fail. | The request did not finish. Check your connection and try again. |
| `RateLimited` | The provider is throttling requests. | Retry below the attempt limit, then fail. | The provider is rate limiting requests. Wait a moment, then try again. |
| `AuthExpired` | Credentials are expired or rejected; a refresh did not help. | User action. | The account sign-in expired. Reconnect the account. |
| `QuotaExceeded` | No space left, or a daily provider cap was hit. | Wait when a delay is known and attempts remain; otherwise fail. | The account is out of space. Free space or connect another account. |
| `NotFound` | A referenced record or remote object does not exist. | Fail. | That item was not found. Refresh the view. |
| `Integrity` | Stored or computed bytes disagree, or a structure is malformed. | Fail. | The data could not be verified. Try again, or restore from a recovery key. |
| `Conflict` | A concurrent change, an existing record, or a state that forbids the action. | Fail. | Another device changed the same item. Refresh and try again. |
| `UserActionRequired` | The user must change input, reconnect, unlock or acknowledge something. | User action. | This action needs your attention before it can continue. |
| `Bug` | An invariant is broken or the app built invalid data. | Fail. | The app hit an internal error. Restart the app. |

The kind is a classification, not a severity. `Bug` is used for impossible states and for invalid data the code itself produced; `Integrity` is used for data that arrived from storage or a provider and failed verification. Integrity failures themselves are described in [Integrity verification](integrity.md).

### Codes

A code is a dot-separated token: lowercase ASCII letters, digits, `_` and `-`, no empty segment. `ErrorCode` allows at most 96 bytes and validates on construction and on deserialization. `ContextToken` uses the same rules for context field names and allows at most 64 bytes.

Examples: `app.vault.invalid_password`, `provider.quota_exceeded`, `storage.verify.checksum`, `vault.replay.cycle`, `protocol.bus.command.full`.

Most types print only the code: `types`, `support`, `vfs`, `crypto`, `vault`, `db`, `storage`, `sync`, `credstore`, `media` and `protocol`. `provider-api`, `oauth-kit` and `testkit` append a detail token and numeric context. `AppError` forwards the wrapped error's text in `Display`, and its `Debug` prints the code, which makes `format!("{error:?}")` a stable identifier.

### One error type per crate

| Crate | Error type | Code family | Kind source |
| --- | --- | --- | --- |
| `types` | `types::Error` (struct with `Cow` code, kind, detail, field) | `types.parse.*`, `types.validate.<record>.<field>`, `types.internal.*` | stored with the value |
| `support` | `support::Error` (struct with detail and optional context) | `support.config.*`, `support.clock.*`, `support.rng.*` | derived from `ErrorDetail` by `stable_kind` |
| `vfs` | `vfs::Error` (19-variant `Copy` enum) | `vfs.tree.*`, `vfs.node.*`, `vfs.parent.*`, `vfs.move.*`, `vfs.name.*`, `vfs.timestamp.*` | `kind()` match per variant |
| `crypto` | `crypto::Error` (`Copy` enum) | `crypto.integrity.*`, `crypto.recovery.*`, `crypto.journal.*`, `crypto.internal.*`, `crypto.rng.*` | `stable_kind` match; most are `Integrity` |
| `vault` | `vault::Error` (struct with code and kind) | `vault.name.*`, `vault.integrity.*`, `vault.replay.*`, `vault.revision.*`, `vault.compaction.*`, `vault.encode.*`, `vault.decode.*`, `vault.rng.*`, `vault.pending.*` | stored; `CATALOG` lists every pair |
| `db` | `db::Error` (struct with code, kind, detail) | `db.open.*`, `db.storage.*`, `db.schema.*`, `db.meta.*`, `db.serialization.*`, `db.journal.*`, `db.projection.*`, `db.rebuild.*`, `db.thumbnail.*` | stored; `rusqlite` failures map to constraint or storage |
| `storage` | `storage::Error` (enum, wraps provider, crypto and support errors) | `storage.placement.*`, `storage.plan.*`, `storage.journal.*`, `storage.reservation.*`, `storage.provider.*`, `storage.commit.*`, `storage.crypto.*`, `storage.verify.*`, `storage.transfer.*` | `stable_kind`; wrapped errors keep their kind and delay |
| `sync` | `sync::Error` (struct with code and kind) | `sync.name.*`, `sync.revision.*`, `sync.envelope.*`, `sync.commit.*`, `sync.rebase.*`, `sync.poll.*`, `sync.rotation.*`, `sync.projection.*` | stored; `CATALOG` lists every pair; a wrapped `vault::Error` keeps its code and kind |
| `provider-api` | `provider_api::Error` (macro-generated catalog) | `provider.*` | one kind per catalog entry |
| `provider-gdrive` | No own type; returns `provider_api::Error` | `provider.*` | HTTP and Drive reason mapping |
| `oauth-kit` | `oauth_kit::Error` (catalog plus support wrapper) | `oauth.*` | fixed per variant; support errors keep their kind |
| `credstore` | `credstore::Error` (code, kind, detail, bounds) | `credstore.*` | stored per constructor |
| `media` | `media::Error` (code, kind, detail) | `media.*` | stored per constructor |
| `protocol` | `protocol::ProtocolError` (12-variant `Copy` enum) | `protocol.*` | fixed per variant |
| `app` | `AppError` (enum over every engine plus its own variants) | engine code passed through; own codes are `app.*` | engine kind passed through; own variants match |
| `ui-gpui` | `ui_gpui::Error` (three port failures) | `ui.identifiers.*`, `ui.dialogs.*`, `ui.clock.*`; `ui.window.open` from `fatal` | port errors are `Transient`; window failure is `Bug` |
| `testkit` (dev only) | `testkit::Error` | `testkit.*` | `Bug` |

`provider-local` reuses `provider_api::Error`. `desktop` uses `app::AppError` for startup and `ui_gpui::StartupOutcome` for the window.

### From a crate error to an `ErrorDto`

1. A command or query returns `Result<_, AppError>`.
2. `AppError` forwards `code()`, `kind()` and `retry_after_ms()` from the wrapped error. Its own variants use a fixed code and a fixed kind.
3. `AppError::to_dto(request_id, vault_id)` builds an `ErrorContext` with the request id when present, the vault id when present, the retry delay when present, and the field token `request`.
4. The code is parsed into `ErrorCode`. If validation fails, the DTO becomes `protocol.error_code.invalid` instead.
5. The result travels as `RequestEvent::Failed` or `QueryReply::Failed`.
6. `ui-gpui` wraps it in `Failure::Bus` and resolves the message through the catalog.

The diagram shows how a crate error becomes a UI message.

```mermaid
flowchart LR
    E["crate error<br/>code + kind"] --> A["AppError<br/>code, kind, retry_after_ms"]
    A --> D["ErrorDto<br/>ErrorCode + ErrorKind + ErrorContext"]
    D --> R["RequestEvent::Failed<br/>QueryReply::Failed"]
    R --> U["Failure::Bus<br/>ui-gpui"]
    U --> C["catalog<br/>exact code, then namespace, then kind"]
    C --> T["one static sentence"]
```

`ErrorDto::from_protocol_error` is the direct path for bus failures. It copies the protocol code and kind and stores the skipped event count in `context.count` for `EventStreamOverflowed`. The UI uses it at the bus boundary; `AppError::Protocol` goes through `to_dto` and therefore loses that count.

### Protocol errors

`ProtocolError` has twelve variants, each with a fixed code and kind.

| Variant | Code | Kind |
| --- | --- | --- |
| `InvalidErrorCode` | `protocol.error_code.invalid` | `Bug` |
| `InvalidContextToken` | `protocol.context_token.invalid` | `Bug` |
| `InvalidProgressRate` | `protocol.progress_rate.invalid` | `UserActionRequired` |
| `CommandBusFull` | `protocol.bus.command.full` | `Transient` |
| `CommandBusClosed` | `protocol.bus.command.closed` | `Bug` |
| `QueryBusFull` | `protocol.bus.query.full` | `Transient` |
| `QueryBusClosed` | `protocol.bus.query.closed` | `Bug` |
| `QueryReplyClosed` | `protocol.bus.query.reply_closed` | `Transient` |
| `QueryStreamClosed` | `protocol.bus.query.stream_closed` | `Bug` |
| `RequestStreamClosed` | `protocol.bus.request_stream.closed` | `Bug` |
| `EventStreamClosed` | `protocol.bus.event_stream.closed` | `Bug` |
| `EventStreamOverflowed` | `protocol.bus.event_stream.overflowed` | `Transient` |

### Provider mapping

`provider-gdrive` maps transport responses to `provider_api::Error`:

- 401 becomes `provider.auth.expired`; a token exchange with `invalid_grant` also becomes `auth_expired`, other exchange failures become `transient`.
- 429 becomes `provider.rate_limited`; the `Retry-After` seconds header is converted to milliseconds when it is a plain number.
- 403 is split by Drive reason: rate-limit reasons become `rate_limited`, storage and file-limit reasons become `quota_exceeded`, `dailyLimitExceeded` becomes `daily_limit` (with the header delay or a one-hour fallback), and permission reasons become a not-found code for stat, download, location, delete and session operations, or `provider.internal` for uploads.
- 404 becomes the not-found code for stat, download, delete, location or session operations; upload and other operations map it to `provider.internal`.
- 408 and 5xx become `transient`; any other status becomes `provider.internal` (`Bug`). Network failures become `transient`.

### Retry decisions

`support::retry_decision(kind, attempt, retry_after_ms, policy)` returns one of four actions:

| Action | Condition |
| --- | --- |
| `Retry { delay_ms: 0 }` | `Transient` or `RateLimited` and `attempt < max_retries` |
| `Wait { delay_ms }` | `QuotaExceeded` with a known delay and attempts remaining |
| `UserActionRequired` | `AuthExpired` or `UserActionRequired` |
| `Fail` | everything else, including attempts at the limit |

The default policy is `transport.max_retries = 5`, with backoff base 500 ms and cap 60 s. `retry_decision_with_jitter` replaces the zero delay with a jittered delay bounded by `base * 2^attempt`, capped. `storage::decide_retry` and `storage::plan_retry` apply this to upload, download and delete loops; `plan_retry` calls the injected `RetryControl` before waiting. The transport side of this is described in [Transport, retries and quota](transport.md).

### Catalog lookup in the UI

`catalog::message_for` resolves in this order:

1. an exact code entry;
2. a namespace entry for the first code segment;
3. the kind fallback.

The exact table covers all twelve `protocol` codes, every `app.*` code except `app.database.unavailable`, the three `ui.*` port codes, `ui.window.open`, `provider.quota_exceeded` and `provider.daily_limit`.

Twelve namespaces have a shared sentence:

| Namespace | Message |
| --- | --- |
| `types`, `support` | The app could not validate a stored value. Restart the app. |
| `vfs` | The vault tree could not apply that change. |
| `storage` | The file could not be stored or retrieved. Check your accounts and try again. |
| `crypto` | The encrypted data could not be verified. Try again, or restore from a recovery key. |
| `vault` | The vault data could not be read safely. Try again, or restore from a recovery key. |
| `sync` | Synchronization could not finish. Check your connection and try again. |
| `db` | The local projection could not be read or updated. Restart the app. |
| `media` | The media information could not be read for this file. |
| `credstore` | The system credential store is unavailable. Check the system keyring. |
| `oauth` | Sign-in could not be completed. Try connecting the account again. |
| `provider` | The storage provider could not complete the request. Check your connection and try again. |

`app`, `protocol` and `ui` have no namespace entry; production codes there are expected to have an exact entry or they fall through to the kind message.

Startup failures use `catalog::message_for_parts(code, kind)` through `fatal::detail_for`, which appends `Error code: {code}`. `desktop` renders that text in the fatal window and exits with status 1.

## Where it lives in the code

| Path | Contents | Crate page |
| --- | --- | --- |
| `crates/types/src/error.rs` | `ErrorKind`, `ErrorDetail`, `types::Error` | [types](../crates/types.md) |
| `crates/support/src/error.rs` | Config and runtime error with detail and context | [support](../crates/support.md) |
| `crates/support/src/error_kind.rs` | `ErrorKindOf` trait | [support](../crates/support.md) |
| `crates/support/src/retry.rs` | `RetryAction`, `RetryPolicy`, retry and backoff functions | [support](../crates/support.md) |
| `crates/vfs/src/error.rs` | Tree and node errors | [vfs](../crates/vfs.md) |
| `crates/crypto/src/error.rs` | Container, key and recovery errors | [crypto](../crates/crypto.md) |
| `crates/vault/src/error.rs` | Vault format, replay and compaction errors with `CATALOG` | [vault](../crates/vault.md) |
| `crates/db/src/error.rs` | Local index and `rusqlite` mapping | [db](../crates/db.md) |
| `crates/storage/src/error.rs` | Placement, journal, transfer and verification errors | [storage](../crates/storage.md) |
| `crates/sync/src/error.rs` | Poll, rebase, rotation and projection errors with `CATALOG` | [sync](../crates/sync.md) |
| `crates/provider-api/src/error.rs` | Generated provider error catalog and `ErrorContext` | [provider-api](../crates/provider-api.md) |
| `crates/provider-gdrive/src/error_map.rs` | HTTP status, Drive reason and OAuth code mapping | [provider-gdrive](../crates/provider-gdrive.md) |
| `crates/oauth-kit/src/error.rs` | PKCE, redirect, listener and browser errors | [oauth-kit](../crates/oauth-kit.md) |
| `crates/credstore/src/error.rs` | Credential store failures | [credstore](../crates/credstore.md) |
| `crates/media/src/error.rs` | Format, frame and thumbnail failures | [media](../crates/media.md) |
| `crates/protocol/src/error.rs` | `ErrorCode`, `ContextToken`, `ErrorContext`, `ErrorDto`, `ProtocolError` | [protocol](../crates/protocol.md) |
| `crates/app/src/error.rs` | `AppError`, engine forwarding, `to_dto` | [app](../crates/app.md) |
| `crates/ui-gpui/src/state/bus.rs` | `Failure::Ui` and `Failure::Bus` | [ui-gpui](../crates/ui-gpui.md) |
| `crates/ui-gpui/src/catalog.rs` | Exact codes, namespaces, kind fallbacks | [ui-gpui](../crates/ui-gpui.md) |
| `crates/ui-gpui/src/error.rs` | The three UI port errors | [ui-gpui](../crates/ui-gpui.md) |
| `crates/ui-gpui/src/fatal.rs` | Startup text, code display, fatal window | [ui-gpui](../crates/ui-gpui.md) |
| `crates/desktop/src/main.rs` | Startup failure rendering and exit status | [desktop](../crates/desktop.md) |

Rustdoc: [`ErrorKind`](../api/types/enum.ErrorKind.html), [`ErrorCode`](../api/protocol/struct.ErrorCode.html), [`ErrorContext`](../api/protocol/struct.ErrorContext.html), [`ErrorDto`](../api/protocol/struct.ErrorDto.html), [`ProtocolError`](../api/protocol/enum.ProtocolError.html), [`AppError`](../api/app/enum.AppError.html), [`RetryAction`](../api/support/enum.RetryAction.html), [`message_for`](../api/ui_gpui/catalog/fn.message_for.html), [`message_for_parts`](../api/ui_gpui/catalog/fn.message_for_parts.html), [`FatalSurface`](../api/ui_gpui/fatal/struct.FatalSurface.html).

Fixtures and tests:

- `crates/vfs/tests/fixtures/error_kinds.txt` and `crates/vfs/tests/error_catalog.rs` pin all 19 `vfs` code/kind pairs.
- `crates/crypto/tests/error_catalog.rs` and `crates/storage/tests/error_catalog.rs` pin their code/kind pairs in code.
- `crates/vault/tests/fixtures/error_catalog.txt` and `crates/sync/tests/fixtures/error_catalog.txt` are compared line by line with each crate's `CATALOG`.
- `crates/support/tests/fixtures/retry_table.txt` pins the retry decision for every kind.
- `crates/protocol/tests/error_dto.rs` pins code validation, context fields and CBOR round trips.
- `crates/app/src/error/tests.rs` pins every `app.*` code and kind, and provider retry context.
- `crates/ui-gpui/src/catalog/tests.rs` pins that every known code has a specific message, messages are plain sentences, each kind has a distinct fallback, and each namespace resolves.
- `crates/ui-gpui/src/fatal/tests.rs` pins startup text and the unknown-code fallback.

## Rules and invariants

1. Every failure has one code and one kind.
2. A code is stable. Renaming a variant may change nothing visible, but changing a code changes the contract.
3. Codes follow the token grammar and fit in 96 bytes; context field names fit in 64 bytes. Both are validated at construction and at decode.
4. An error's `Display` starts with its code. No error message contains provider text.
5. `ErrorKind` is one of the nine values. Adding or renaming a kind is a contract change.
6. Retry delays are milliseconds in `ErrorContext::retry_after_ms`. Provider mappings fill it from `Retry-After`; the daily-limit path falls back to a one-hour escalation delay.
7. Context carries identifiers and counts only: account, node, vault, request, field, delay, count. It never carries paths, tokens, key material or free text.
8. Wrappers preserve the code and kind of the error they wrap. `storage` also preserves the provider retry delay.
9. A new code that can reach the UI comes with an exact catalog message. Namespace fallback is for engine codes, not for `app`, `protocol` or `ui` codes.
10. Catalog messages are static, end with a full stop, contain no code string and no backticks.
11. A failure is reported as data, not raised: a command ends in `Failed(ErrorDto)` and a query in `QueryReply::Failed`.
12. Construction does not panic on bad input; invalid codes become a protocol error.

## Limitations and trade-offs

- **One kind per error is coarse.** A failure can be both transient and a quota problem; the classification picks one meaning, and retry behavior follows it.
- **Kinds are chosen by origin, not by recoverability.** For example, an unknown 403 from Drive becomes `provider.internal` (`Bug`), which is not retried, even though the cause may be a permission setup the user can fix.
- **Catalog messages have no parameters.** `retry_after_ms`, the skipped event count and identifiers are available in the DTO but never appear in the sentence. The user is told to wait or retry, not for how long.
- **Namespace fallback hides specific engine codes.** Every `vault.*` integrity failure shows the same vault sentence; only codes with exact entries get a tailored message.
- **Most context fields are unused.** `app` fills the request id, vault id, retry delay and the field token `request`. No production path fills `account_id` or `node_id`; `count` is filled only by `ErrorDto::from_protocol_error`, and `field` is `request` even for query failures that carry no request id.
- **`app.database.unavailable` has no exact catalog message.** It is absent from the catalog table and from the UI catalog test's code list, so it renders the `Bug` fallback. The code exists at `crates/app/src/error.rs:38` and is returned when a shared persistence lock is unavailable.
- **The UI's own failure enum has only three variants, all port errors.** Port errors are always `Transient` and their messages come from the same catalog.
- **Catalog tests check presence and style, not accuracy.** A code can have a sentence that passes every assertion and still describes the wrong failure.
- **The text is English only.** There is no localization layer; messages are `&'static str`.
- **Startup has one free-form path.** A data-directory failure in `crates/desktop/src/main.rs` puts the path and the OS error directly into the fatal window, outside the catalog. Other startup failures use `fatal::detail_for` and the catalog message.
- **Source chains do not cross the bus.** Only code, kind and context survive. Debugging a wrapped engine error therefore relies on logs, not on the DTO.
- **`AppError::Protocol` drops the overflow count.** Going through `to_dto` keeps the code and kind but not `context.count`; only `ErrorDto::from_protocol_error` preserves it.
