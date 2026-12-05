# protocol

## Purpose

`protocol` defines the message contract between the user interface and the core: commands, queries, request events, global events, results and the DTOs both sides share. It also carries the transport handles (`CoreHandle`, `CommandHandle`, `QueryHandle`) that connect the two sides over in-process channels.

It is not responsible for executing commands, answering queries, storing anything, or validating domain data. It has no I/O, no runtime-specific types, and no dependency on any engine crate. The encoding it defines is a frozen contract; see [UI and core message bus](../concepts/ui-bus.md) and [Error model](../concepts/error-model.md).

## Position in the workspace

`protocol` depends on [`types`](types.md) (identifiers, enums such as `ErrorKind`, `NodeStatus`, `EncryptionMode`) plus `serde`, `async-channel`, `async-broadcast`, `zeroize` and `thiserror`.

Two crates depend on it in `[dependencies]`, and `desktop` uses it in tests:

- `ui-gpui` depends on `protocol` and `types` only. It submits commands and queries and renders `GlobalEvent` values, so it needs the message types and the transport handles but nothing else.
- `app` implements the other end: `crates/app/src/dispatch.rs` drains `CommandRequest` and `QueryEnvelope` and writes `RequestEvent` and `GlobalEvent` back. `app` builds the channels and constructs the `CoreHandle` in `crates/app/src/builder/mod.rs::UnifsAppBuilder::build`.
- [`desktop`](desktop.md) declares the dependency but uses `protocol` only in its own tests; production wiring passes the `CoreHandle` from `app` into `ui-gpui` without naming message types.

Because both ends depend on `protocol` and neither depends on the other, the crate is the only shared vocabulary. See [app](app.md) and [ui-gpui](ui-gpui.md).

<!-- dependency-graph -->

## Dependency graph

Direct workspace dependencies and dependents, read from the Cargo manifests.

```mermaid
flowchart LR
    types --> protocol
    protocol --> app
    protocol --> ui_gpui
    app["app"]
    protocol["protocol"]
    types["types"]
    ui_gpui["ui-gpui"]
```

## Main types and traits

| Name | Rustdoc link | Role |
| --- | --- | --- |
| `CoreHandle` | [struct.CoreHandle.html](../api/protocol/struct.CoreHandle.html) | UI-side endpoint: submits commands, sends queries, receives global events. Cloneable. |
| `CommandRequest` | [struct.CommandRequest.html](../api/protocol/struct.CommandRequest.html) | A `CommandEnvelope` plus the `RequestEventSender` the core answers through. |
| `CommandHandle` | [struct.CommandHandle.html](../api/protocol/struct.CommandHandle.html) | UI-side handle for one submitted command; polls its `RequestEvent` stream. |
| `RequestEventSender` | [struct.RequestEventSender.html](../api/protocol/struct.RequestEventSender.html) | Core-side writer for one command's `RequestEvent` stream. |
| `QueryEnvelope` | [struct.QueryEnvelope.html](../api/protocol/struct.QueryEnvelope.html) | A `Query` plus the one-shot `QueryReplySender`. |
| `QueryReplySender` | [struct.QueryReplySender.html](../api/protocol/struct.QueryReplySender.html) | Core-side, single-use reply writer. Consumed by `reply` or `fail`. |
| `QueryHandle` | [struct.QueryHandle.html](../api/protocol/struct.QueryHandle.html) | UI-side handle for one query; receives at most one `QueryReply`. |
| `QueryReply` | [enum.QueryReply.html](../api/protocol/enum.QueryReply.html) | `Ok(QueryResult)` or `Failed(ErrorDto)`. |
| `Command` | [enum.Command.html](../api/protocol/enum.Command.html) | The 19 operations the UI can ask for. |
| `CommandEnvelope` | [struct.CommandEnvelope.html](../api/protocol/struct.CommandEnvelope.html) | `RequestId` plus `Command`; the unit submitted on the command bus. |
| `CommandKind` | [enum.CommandKind.html](../api/protocol/enum.CommandKind.html) | Tag for `Command` without its payload. |
| `IdempotencyKey` | [struct.IdempotencyKey.html](../api/protocol/struct.IdempotencyKey.html) | Newtype over `RequestId`; the replay key of a submission. |
| `ReplayState`, `classify_submission` | [enum.ReplayState.html](../api/protocol/enum.ReplayState.html), [fn.classify_submission.html](../api/protocol/fn.classify_submission.html) | Decides `Replay` or `FirstSubmission` by comparing request identifiers. |
| `Query` | [enum.Query.html](../api/protocol/enum.Query.html) | The 10 read requests. |
| `QueryResult` | [enum.QueryResult.html](../api/protocol/enum.QueryResult.html) | One typed payload per `Query` variant. |
| `RequestEvent` | [enum.RequestEvent.html](../api/protocol/enum.RequestEvent.html) | Per-command stream: `Accepted`, `Progress`, `Completed`, `Failed`. |
| `GlobalEvent` | [enum.GlobalEvent.html](../api/protocol/enum.GlobalEvent.html) | Broadcast state changes: sync state, account status, flags, recovery status, lock state, operation progress. |
| `CommandResult` | [enum.CommandResult.html](../api/protocol/enum.CommandResult.html) | Typed success payload of each command. |
| `UnlockMethod` | [enum.UnlockMethod.html](../api/protocol/enum.UnlockMethod.html) | Whether a vault was unlocked by `Password` or `RecoveryKey`. |
| `ErrorDto` | [struct.ErrorDto.html](../api/protocol/struct.ErrorDto.html) | Wire error: validated `code`, `ErrorKind`, safe `ErrorContext`. |
| `ErrorCode` | [struct.ErrorCode.html](../api/protocol/struct.ErrorCode.html) | Validated dotted code string, at most 96 bytes. |
| `ErrorContext` | [struct.ErrorContext.html](../api/protocol/struct.ErrorContext.html) | Optional safe fields: account, node, vault, request, field token, retry delay, count. |
| `ContextToken` | [struct.ContextToken.html](../api/protocol/struct.ContextToken.html) | Validated identifier for a context field name, at most 64 bytes. |
| `ProtocolError` | [enum.ProtocolError.html](../api/protocol/enum.ProtocolError.html) | This crate's own error type for bus and validation failures. |
| `SecretString` | [struct.SecretString.html](../api/protocol/struct.SecretString.html) | Zeroizing string that redacts in `Debug`, `Display` and serde. |
| `RecoveryKeySet` | [struct.RecoveryKeySet.html](../api/protocol/struct.RecoveryKeySet.html) | Exactly five `SecretString` recovery keys. |
| `ProtocolVersion`, `PROTOCOL_VERSION` | [struct.ProtocolVersion.html](../api/protocol/struct.ProtocolVersion.html), [constant.PROTOCOL_VERSION.html](../api/protocol/constant.PROTOCOL_VERSION.html) | Version newtype and the frozen constant `1`. |
| `MESSAGE_CATALOG` | [constant.MESSAGE_CATALOG.html](../api/protocol/constant.MESSAGE_CATALOG.html) | Frozen list of message names for every variant family. |
| `ProgressCoalescer` | [struct.ProgressCoalescer.html](../api/protocol/struct.ProgressCoalescer.html) | Rate limiter for progress updates. |
| `Progress`, `ProgressUnit` | [struct.Progress.html](../api/protocol/struct.Progress.html), [enum.ProgressUnit.html](../api/protocol/enum.ProgressUnit.html) | Completed/total pair with `Bytes`, `Items` or `Steps`. |
| `NodeSummary`, `FileDetail` | [struct.NodeSummary.html](../api/protocol/struct.NodeSummary.html), [struct.FileDetail.html](../api/protocol/struct.FileDetail.html) | Listing entry and full file record, including hashes, flag reason and media. |
| `AccountSummary`, `StorageStatsReport` | [struct.AccountSummary.html](../api/protocol/struct.AccountSummary.html), [struct.StorageStatsReport.html](../api/protocol/struct.StorageStatsReport.html) | Account rows and per-account capacity totals. |
| `SessionState`, `SessionStateReport` | [enum.SessionState.html](../api/protocol/enum.SessionState.html), [struct.SessionStateReport.html](../api/protocol/struct.SessionStateReport.html) | `NoVault`/`Locked`/`Unlocked` state and its report wrapper. |
| `SettingsSnapshot` | [struct.SettingsSnapshot.html](../api/protocol/struct.SettingsSnapshot.html) | Current encryption default and launch-password flag. |
| `SyncState`, `FlagReason`, `OperationKind` | [enum.SyncState.html](../api/protocol/enum.SyncState.html), [enum.FlagReason.html](../api/protocol/enum.FlagReason.html), [enum.OperationKind.html](../api/protocol/enum.OperationKind.html) | State labels used by `GlobalEvent`, `FileDetail` and operation progress. |
| `OperationSummary`, `OperationState`, `OperationList` | [struct.OperationSummary.html](../api/protocol/struct.OperationSummary.html), [enum.OperationState.html](../api/protocol/enum.OperationState.html), [struct.OperationList.html](../api/protocol/struct.OperationList.html) | Running and finished operations with kind, state and progress. |

`MESSAGE_CATALOG` is a `&[&str]` of names, not a lookup table: `envelope.Command`, one entry per `Command`, `CommandResult`, `Query`, `QueryResult`, `RequestEvent` and `GlobalEvent` variant, plus `protocol.ProtocolVersion`.

## How it works

The diagram shows the three message families: a command travels as a `CommandRequest` and answers through a `RequestEvent` stream, a query answers with one `QueryReply`, and `GlobalEvent` values fan out from the core.

```mermaid
flowchart LR
    subgraph ui["UI side"]
        CE[CommandEnvelope]
        CH[CoreHandle]
        CHandle[CommandHandle]
        QHandle[QueryHandle]
    end
    subgraph core["Core side"]
        CR[CommandRequest]
        RES[RequestEventSender]
        QE[QueryEnvelope]
        QRS[QueryReplySender]
        GE[GlobalEvent]
    end
    RE["RequestEvent: Accepted / Progress / Completed or Failed"]
    QR["QueryReply: Ok / Failed"]

    CE -->|submit| CH
    CH -->|try_send CommandRequest| CR
    CR -->|into_parts| RES
    RES -->|send| RE
    RE -->|try_next_event| CHandle
    CH -->|query, try_send QueryEnvelope| QE
    QE -->|into_parts| QRS
    QRS -->|reply or fail| QR
    QR -->|try_receive| QHandle
    GE -->|async_broadcast| CH
```

### Submitting a command

1. The UI creates a `RequestId` and a `Command`, then wraps them in `CommandEnvelope::new`.
2. `CoreHandle::submit` creates an unbounded `async_channel` for this request's events, wraps the envelope and a `RequestEventSender` into a `CommandRequest`, and `try_send`s it on the bounded command channel.
3. It returns a `CommandHandle` holding the same `RequestId` and the receiving end. A full channel returns `ProtocolError::CommandBusFull`; a dropped receiver returns `CommandBusClosed`.
4. The core calls `CommandRequest::into_parts`, keeps the sender, and emits `RequestEvent::Accepted`, zero or more `Progress`, then exactly one `Completed(CommandResult)` or `Failed(ErrorDto)`.
5. Dropping the `CommandHandle` closes the event channel, so `RequestEventSender::send` starts returning `RequestStreamClosed`. `app` ignores that error with `let _ = events.send(...)`, so dropping a handle abandons the result but does not cancel the work.

The per-request channel is unbounded, so progress cannot block the worker; backpressure exists only on the shared command and query channels.

### Answering a query

1. `CoreHandle::query` creates a `bounded(1)` reply channel and sends a `QueryEnvelope` carrying a `QueryReplySender`.
2. The core calls `into_parts` and then exactly one of `reply(QueryResult)` or `fail(ErrorDto)`. Both consume the sender, so a second reply is impossible by construction.
3. The `QueryHandle` receives the single `QueryReply`; the next poll returns `QueryStreamClosed` because the channel is closed and empty.
4. A full or closed query channel maps to `QueryBusFull` or `QueryBusClosed`.

### Broadcasting global events

`CoreHandle` holds an `async_broadcast::Receiver<GlobalEvent>`. Every clone listens to the same channel, so one event reaches every live receiver. `try_next_event` maps an empty queue to `Ok(None)`, a closed sender to `EventStreamClosed`, and a dropped event to `EventStreamOverflowed { skipped }`. `app` enables overflow with `set_overflow(true)`, so a slow receiver loses events instead of stalling the core.

`ui-gpui` does not poll: it clones the receiver and awaits `recv()` (`crates/ui-gpui/src/shell/events.rs`). There an overflow arrives as a receive error, and `is_closed()` distinguishes "stream closed" from "events were skipped"; the latter triggers `recover_from_overflow`, which reissues the launch and destination queries.

### Keeping one request idempotent

`CommandEnvelope::idempotency_key` returns `IdempotencyKey(request_id)`. `classify_submission` compares only the identifiers: the same id is `Replay` even when the command body differs, a different id is `FirstSubmission` even when the command is identical. `app` uses this through its operation registry (`crates/app/src/dispatch.rs::prepare`): a replay resends the recorded terminal event, or waits for the original run to finish, instead of executing the command again.

### Coalescing progress

`ProgressCoalescer::new(rate)` validates `1..=1000`, stores `min_interval_ms = 1000 / rate` (integer division) and starts with no recorded instant. `observe(now, progress)` always emits the first observation. Afterwards it suppresses an observation whose elapsed time is below `min_interval_ms`, and it suppresses any observation whose timestamp is earlier than the recorded one without moving the record backwards. `reset` clears the record so the next observation emits immediately.

`app` owns one coalescer per upload or download (`crates/app/src/progress.rs::BusProgress`), feeds it the injected `Clock` time, and writes the accepted `Progress` into both `RequestEvent::Progress` and `GlobalEvent::OperationProgress`.

## Key design decisions

- **Bounded ingress, unbounded per-request streams.** The command and query channels carry caller-controlled load and are bounded. The per-command event stream and the per-query reply channel are created per request, so they cannot grow the shared queue; the reply channel is `bounded(1)` because the protocol allows exactly one reply.
- **The request identifier is the idempotency key.** `IdempotencyKey` wraps `RequestId` instead of hashing the command, so `classify_submission` can detect a replay from the identifier alone and the registry never has to diff payloads.
- **Reply senders are consumed.** `QueryReplySender::reply` and `fail` take `self`, which turns the one-reply rule into a compile-time property instead of a runtime check.
- **Errors are data, not strings.** `ErrorDto` carries a validated `ErrorCode`, an `ErrorKind` and a safe `ErrorContext`, so the UI can pick a message and retry policy without parsing server text. `ErrorCode` and `ContextToken` validate on both construction and deserialization, so a malformed value cannot enter through CBOR either.
- **Secrets are structurally unwritable.** `SecretString` wraps `Zeroizing<String>` and its serde serializer writes the literal `"[secret]"`; its `Debug`/`Display` write `"[redacted]"`. Logging or encoding a secret therefore produces a placeholder, not the value.
- **Tagged enums for the wire.** Every message enum uses `#[serde(tag = ..., content = "payload")]`, and `RecoveryKeySet`/`ProtocolVersion`/`IdempotencyKey` use `#[serde(transparent)]`. The `command`, `query` and `event` tag names are asserted with CBOR key checks; the `reply` and `result` tags are not, so the tests would not catch a rename there.
- **The catalog is a frozen list.** `MESSAGE_CATALOG` is compared line for line against a fixture, so adding a variant without adding its name fails the suite. Names use the variant spelling, which keeps them stable across message text changes.
- **No runtime types in the bus.** The channels are `async-channel` and `async-broadcast`, which are runtime-agnostic. Tokio appears only in `app`; `ui-gpui` and `desktop` do not depend on it.

## Errors

`ProtocolError` is a `Copy` enum with 12 variants. Each variant has a fixed code string and an `ErrorKind`:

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

The `Display` implementation prints the code, so `to_string()` is already the stable identifier.

Callers convert with `ErrorDto::from_protocol_error`, which copies the code and kind and, for `EventStreamOverflowed`, stores the skipped count in `context.count`. `ui-gpui` does this at the bus boundary (`crates/ui-gpui/src/state/bus.rs::Failure::protocol`) and maps each code to a user message in `crates/ui-gpui/src/catalog.rs`. A full command or query bus is treated as transient and retried once; overflow is reported as "some updates were missed" and the caller refreshes.

`ErrorDto` itself is not produced by `protocol` for domain failures — `app` builds those from its own error type. `protocol` only guarantees the shape and the validation rules.

## Configuration and features

No Cargo features. The crate has no configuration keys and reads no environment.

Tunable input comes through constructor arguments:

- `ProgressCoalescer::new(rate)` accepts `1..=1000`; `app` passes `bus.progress_max_rate` from `~/.config/unifs/config.toml`, default `10` (`crates/support/src/config/mod.rs::AppConfig`).
- `CoreHandle::new` takes the three channel endpoints. `app` sizes them with `DEFAULT_COMMAND_CAPACITY = 64`, `DEFAULT_QUERY_CAPACITY = 64` and `DEFAULT_EVENT_CAPACITY = 256` (`crates/app/src/builder/mod.rs`).

Fixed constants inside the crate:

- `PROTOCOL_VERSION = ProtocolVersion(1)`.
- `ERROR_CODE_MAX_LEN = 96` and `CONTEXT_TOKEN_MAX_LEN = 64` in `crates/protocol/src/error.rs`.
- `MAX_EVENTS_PER_SECOND = 1000` and `MILLIS_PER_SECOND = 1000` in `crates/protocol/src/progress.rs`.
- `RecoveryKeySet` holds exactly five keys; any other length fails deserialization.

## Testing

The crate has no `#[cfg(test)]` modules; all coverage is integration tests in `crates/protocol/tests`, 14 files:

- `command_messages.rs`, `query_messages.rs`, `command_results.rs`, `request_events.rs`, `global_events.rs`, `error_dto.rs`, `recovery_key_set.rs`, `secret_string.rs`, `session_state_report.rs`, `thumbnail_query.rs`, `idempotency.rs` and `version_and_catalog.rs` round-trip each message type through CBOR and assert the tag names, variant coverage and redaction.
- `bus_endpoints.rs` wires real `async_channel` and `async_broadcast` endpoints around a `CoreHandle` and asserts delivery, full and closed channel errors, single-reply semantics, event fan-out and overflow reporting. It is the reference for how the channels are meant to be built.
- `progress_coalescing.rs` and `idempotency.rs` add `proptest` properties: emitted progress events stay within the configured rate over arbitrary timestamps, and replay holds exactly when the identifiers are equal.

Helpers live in `crates/protocol/tests/common/mod.rs`: `round_trip` encodes, decodes and re-encodes to prove the encoding is stable, and `decoded` returns the decoded value. Fixtures under `crates/protocol/tests/fixtures/` hold the secret test value, the catalog text and the version number; they are compared literally.

No mocks are needed — the channels are the real implementation. Run:

```sh
cargo nextest run -p protocol
```

## Gotchas

- **Serialization drops secrets by design.** `SecretString` always encodes as `"[secret]"`, so a `Command::UnlockVault` or a `RecoveryKeySet` that is encoded and decoded comes back with the placeholder, not the key. This is asserted in `secret_string.rs` and `recovery_key_set.rs`. The live bus passes values by move, so nothing is lost in production; do not add a byte-level hop for secret-bearing messages.
- **Serde is the contract, not the transport.** Nothing in `app`, `ui-gpui` or `desktop` encodes protocol messages today. The derives and round-trip tests exist to freeze the encoding; changing a tag, a variant name or a field name is a contract change.
- **`contains_secret` is a hand-maintained list.** `CommandKind::contains_secret` matches six variants. A new secret-bearing command must be added there or its `Debug` and encoding will leak.
- **`classify_submission` ignores the command body.** Same `RequestId` means replay even for a completely different command. The app relies on this; do not "improve" it by comparing payloads.
- **The event stream requires `&mut self`.** `submit` and `query` take `&self`, but `try_next_event` and `event_receiver` take `&mut CoreHandle` because polling an `async_broadcast::Receiver` needs it. `ui-gpui` therefore calls `event_receiver()` once and clones the receiver into its async event task rather than polling the handle.
- **Dropping a `CommandHandle` does not cancel the work.** The core ignores the failed send and finishes the operation; cancelling is the separate `CancelOperation` command, which targets the request identifier.
- **A lost handle also loses the result.** The terminal `RequestEvent` is sent once on the per-request channel. Nothing replays it unless `app`'s operation registry still holds it and the same `RequestId` is submitted again.
- **Overflow is normal.** With overflow enabled, a slow UI receives `EventStreamOverflowed` instead of the missed events. Treat it as "refresh from the source", not as a fatal error.
- **Query channel capacity is one, and the sender is dropped after replying.** A `QueryHandle` polled before the reply but after the sender is dropped reports `QueryStreamClosed`, not an empty queue. Only a live sender with no reply yields `Ok(None)`.
- **`CommandEnvelope` and `CoreHandle` are cloneable.** Retrying a submission means resubmitting the same envelope, which is why the envelope is cloneable and the identifier is chosen before submission. `CommandRequest` is also cloneable, but the core consumes it once.
- **`InvalidProgressRate` is `UserActionRequired`, not `Bug`.** The value comes from the user's configuration file, so the UI asks the user to fix a value between 1 and 1000.
- **`MESSAGE_CATALOG` has no consumer yet.** Nothing outside this crate reads it; `ui-gpui` maps error codes with its own table. The catalog's only current job is to fail when a variant is added without a name.
- **`ProgressCoalescer::reset` has no production caller.** Only the tests call it. A new operation gets a new coalescer, so the first emission is already immediate; use `reset` only when reusing one coalescer across phases.
- **Folder operations carry no encryption choice.** `CreateFolder`, `Rename` and `Move` have no encryption field, so per-file encryption cannot be overridden for them (recorded in `KNOWN_ISSUES.md`).
- **`AccountSummary`'s `Debug` redacts `display_identifier`.** It contains an email address. Use the field directly when the UI must display it; never log the struct.
