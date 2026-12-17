# oauth-kit

## Purpose

`oauth-kit` implements the provider-independent half of an OAuth 2.0 authorization-code flow with PKCE and a loopback redirect: verifier and state generation, the S256 challenge, redirect path validation, a loopback HTTP listener behind a port, a browser launcher port, and a wait loop with timeout and cancellation. It does not know any provider. Authorization URLs, scopes, client IDs, token exchange and credential storage belong to the caller; [provider-gdrive](provider-gdrive.md) supplies them.

```mermaid
flowchart LR
    subgraph kit["oauth-kit"]
        PK["PKCE verifier + S256"]
        ST["state generation + compare"]
        LP["loopback listener"]
        BL["browser launcher port"]
        WM["wait loop: timeout, cancel"]
    end
    subgraph caller["caller: provider-gdrive"]
        AU["authorization URL"]
        SC["scopes, client id"]
        TX["token exchange"]
        CS["credential storage"]
    end
    SC --> AU
    PK --> AU
    AU --> BL
    LP --> WM
    ST --> WM
    WM --> TX
    TX --> CS
```

## Position in the workspace

The crate depends on [support](support.md) for `Clock`, `Rng`, `ErrorKindOf` and `Error`, and on [types](types.md) for `Timestamp` and `ErrorKind`. It uses `sha2` for S256, `subtle` for constant-time comparison, `base64` and `percent-encoding` for encoding, `tokio` for the socket and timers, `open` for the default browser launcher, and `zeroize` for secret buffers.

Two crates depend on it:

- [provider-gdrive](provider-gdrive.md) runs the consent flow: it generates PKCE material and state, builds the listener and the authorization URL, opens the browser, and waits for the code (`crates/provider-gdrive/src/factory.rs::consent`).
- [app](app.md) imports `BrowserLauncher` and `DefaultBrowserLauncher` for its browser port (`crates/app/src/ports.rs:8`).

The split keeps network and browser effects behind ports. The wait logic is a pure state machine, so tests drive it with scripted ports and no sockets. See [OAuth and PKCE](../concepts/oauth-pkce.md) and [Ports and injection](../concepts/ports-and-injection.md).

```mermaid
flowchart LR
    G["provider-gdrive::consent"] --> PK["generate PKCE + state"]
    G --> LB["begin_loopback"]
    G --> URL["build authorization URL"]
    G --> BR["BrowserLauncher::open"]
    G --> W["await_callback"]
    A["app::ports"] --> DB["BrowserLauncher / DefaultBrowserLauncher"]
    DB -.-> BR
```

<!-- dependency-graph -->

## Dependency graph

Direct workspace dependencies and dependents, read from the Cargo manifests.

```mermaid
flowchart LR
    support --> oauth_kit
    types --> oauth_kit
    oauth_kit --> app
    oauth_kit --> provider_gdrive
    app["app"]
    oauth_kit["oauth-kit"]
    provider_gdrive["provider-gdrive"]
    support["support"]
    types["types"]
```

## Main types and traits

| Name | Rustdoc | Role |
| --- | --- | --- |
| `generate_pkce` | [fn.generate_pkce](../api/oauth_kit/fn.generate_pkce.html) | Draws 32 random bytes and returns the 43-character verifier and its S256 challenge. |
| `challenge_of` | [fn.challenge_of](../api/oauth_kit/fn.challenge_of.html) | Validates a verifier and computes its S256 challenge. |
| `generate_state` | [fn.generate_state](../api/oauth_kit/fn.generate_state.html) | Draws 32 random bytes and returns a 43-character state value. |
| `states_match` | [fn.states_match](../api/oauth_kit/fn.states_match.html) | Constant-time equality with a length check; rejects an empty expected state. |
| `SecretValue` | [struct.SecretValue](../api/oauth_kit/struct.SecretValue.html) | Secret buffer with redacted `Debug`, constant-time equality, explicit `wipe` and zeroize on drop. |
| `LoopbackPort` | [trait.LoopbackPort](../api/oauth_kit/trait.LoopbackPort.html) | Socket port: bind, accept, read, write, close connection, close listener. |
| `TokioLoopbackPort` | [struct.TokioLoopbackPort](../api/oauth_kit/struct.TokioLoopbackPort.html) | Default `LoopbackPort` over `tokio::net::TcpListener`. |
| `default_loopback_port` | [fn.default_loopback_port](../api/oauth_kit/fn.default_loopback_port.html) | Builds a `TokioLoopbackPort` after checking the poll interval and runtime flavor. |
| `Accepted` | [enum.Accepted](../api/oauth_kit/enum.Accepted.html) | Accept result: connection, deadline, cancellation or I/O failure. |
| `ReadOutcome` | [enum.ReadOutcome](../api/oauth_kit/enum.ReadOutcome.html) | Complete request bytes or a dropped connection. |
| `ResponseWritten` | [enum.ResponseWritten](../api/oauth_kit/enum.ResponseWritten.html) | Whether the HTTP response was sent. |
| `LoopbackSession` | [struct.LoopbackSession](../api/oauth_kit/struct.LoopbackSession.html) | Open listener with its redirect URI and port; closes the listener on drop. |
| `begin_loopback` | [fn.begin_loopback](../api/oauth_kit/fn.begin_loopback.html) | Checks cancellation, validates the path and binds the listener. |
| `await_callback` | [fn.await_callback](../api/oauth_kit/fn.await_callback.html) | Consumes the session and waits for the authorization code. |
| `close_session` | [fn.close_session](../api/oauth_kit/fn.close_session.html) | Closes the session by dropping it. |
| `BrowserLauncher` | [trait.BrowserLauncher](../api/oauth_kit/trait.BrowserLauncher.html) | Port with one method, `open(url)`. |
| `DefaultBrowserLauncher` | [struct.DefaultBrowserLauncher](../api/oauth_kit/struct.DefaultBrowserLauncher.html) | Launcher backed by the `open` crate. |
| `classify_request` | [fn.classify_request](../api/oauth_kit/fn.classify_request.html) | Pure classification of one HTTP request against the expected path and state. |
| `RequestOutcome` | [enum.RequestOutcome](../api/oauth_kit/enum.RequestOutcome.html) | Malformed, not GET, wrong path, or a callback result. |
| `CallbackOutcome` | [enum.CallbackOutcome](../api/oauth_kit/enum.CallbackOutcome.html) | Malformed, denied, state mismatch, or success with the code. |
| `WaitMachine` | [struct.WaitMachine](../api/oauth_kit/struct.WaitMachine.html) | Pure two-state machine that turns port events into step results. |
| `WaitContext` | [struct.WaitContext](../api/oauth_kit/struct.WaitContext.html) | Redirect path plus expected state; its `Debug` redacts the state. |
| `WaitState`, `WaitEvent`, `WaitOutcome`, `StepResult` | [enum.WaitState](../api/oauth_kit/enum.WaitState.html), [enum.WaitEvent](../api/oauth_kit/enum.WaitEvent.html), [enum.WaitOutcome](../api/oauth_kit/enum.WaitOutcome.html), [enum.StepResult](../api/oauth_kit/enum.StepResult.html) | Machine inputs, internal state, final outcome and per-event result. |
| `Response` | [enum.Response](../api/oauth_kit/enum.Response.html) | HTTP response variants: success page, failure page, 404, 405, 400. |
| `success_page`, `failure_page` | [fn.success_page](../api/oauth_kit/fn.success_page.html), [fn.failure_page](../api/oauth_kit/fn.failure_page.html) | Static HTML bodies compiled into the binary. |
| `build_redirect_uri`, `validate_redirect_path` | [fn.build_redirect_uri](../api/oauth_kit/fn.build_redirect_uri.html), [fn.validate_redirect_path](../api/oauth_kit/fn.validate_redirect_path.html) | Redirect path rules and the `http://127.0.0.1:{port}{path}` URI. |
| `decode_form_component` | [fn.decode_form_component](../api/oauth_kit/fn.decode_form_component.html) | Strict form decoding: `+` is a space, malformed escapes are rejected. |
| `MalformedComponent` | [struct.MalformedComponent](../api/oauth_kit/struct.MalformedComponent.html) | Error of `decode_form_component`: a bad percent escape or a non-UTF-8 value. |
| `validate_cancel_poll_interval` | [fn.validate_cancel_poll_interval](../api/oauth_kit/fn.validate_cancel_poll_interval.html) | Checks the cancel poll interval, 10 to 5000 ms, and returns it. |
| `Error`, `ErrorContext`, `ErrorDetail` | [struct.Error](../api/oauth_kit/struct.Error.html), [struct.ErrorContext](../api/oauth_kit/struct.ErrorContext.html), [enum.ErrorDetail](../api/oauth_kit/enum.ErrorDetail.html) | Stable code, detail token and numeric context. |
| `ErrorKindOf` | [trait.ErrorKindOf](../api/oauth_kit/trait.ErrorKindOf.html) | Re-export of the support trait; `Error::kind()` is the direct accessor. |

```mermaid
classDiagram
    class LoopbackPort {
        <<trait>>
        +bind_loopback()
        +accept_until()
        +read_request()
        +write_response()
        +close_connection()
        +close_listener()
    }
    class TokioLoopbackPort
    class BrowserLauncher {
        <<trait>>
        +open(url)
    }
    class DefaultBrowserLauncher
    class LoopbackSession {
        +redirect_uri()
        +port_number()
    }
    class WaitMachine {
        +step(event)
    }
    LoopbackPort <|.. TokioLoopbackPort
    BrowserLauncher <|.. DefaultBrowserLauncher
    LoopbackSession --> LoopbackPort
    WaitMachine ..> LoopbackPort : turns events into steps
```

## How it works

### Flow

1. `generate_pkce(&mut rng)` fills 32 bytes, encodes them as unpadded base64url, and returns a 43-character verifier plus `base64url(SHA-256(verifier))`. `generate_state(&mut rng)` fills 32 bytes the same way and returns a 43-character state.
2. `default_loopback_port(cancel_poll_ms, clock)` validates the poll interval, requires a multi-thread tokio runtime, reads the clock once as an anchor, and returns a `TokioLoopbackPort`. It does not bind yet.
3. `begin_loopback(path, cancel, port)` returns `wait_cancelled` if cancellation is already set, validates the path, then binds `127.0.0.1:0`. The kernel picks the port.
4. The caller reads `session.redirect_uri()`, builds the authorization URL with the challenge and opens it with a `BrowserLauncher`. If opening fails, the caller drops the session.
5. `await_callback(session, state, timeout_ms, cancel, clock)` validates the timeout, computes a deadline, and loops: the port accepts or reads, `WaitMachine` decides, the port writes the response and closes the connection or continues.
6. On the end event the session is dropped, which closes the listener. Success returns the `code` parameter as a `SecretValue`; every other outcome becomes an `Error`.

The listener is bound before the browser opens, because the redirect URI must contain the actual port.

The diagram shows the consent flow from PKCE and state generation through the loopback callback to the wait machine's success and error outcomes.

```mermaid
graph TD
    Rng[Rng] --> Material["generate_pkce / generate_state"]
    Material --> Url["authorization URL built by the caller"]
    Bind["begin_loopback: bind 127.0.0.1:0"] --> Session["LoopbackSession"]
    Session -->|"redirect_uri()"| Url
    Url --> Launch["BrowserLauncher::open"]
    Launch --> Wait["await_callback"]
    Wait --> Machine["WaitMachine"]
    Machine -->|"request bytes"| Classify["classify_request"]
    Classify -->|"outcome"| Machine
    Machine -->|"Success"| Code["code: SecretValue"]
    Machine -->|"Timeout / Cancelled / ListenerIoFailed"| Error["Error"]
    Machine -->|"Denied / StateMismatch / Malformed"| Error
```

### Wait machine

`WaitMachine` starts in `Listening`. Each state handles its own events; an event the driver cannot normally produce in that state does not end the wait.

| State | Event | Result |
| --- | --- | --- |
| `Listening` | `Accepted` | Move to `Reading`. |
| `Listening` | `Deadline` / `Cancelled` / `AcceptIoFailed` | End as `Timeout` / `Cancelled` / `ListenerIoFailed`. |
| `Listening` | request bytes or dropped connection | Stay in `Listening`. |
| `Reading` | request bytes | Classify; keep waiting with a response, or end. |
| `Reading` | dropped connection | Back to `Listening`, no response. |
| `Reading` | `Deadline` / `Cancelled` | End as `Timeout` / `Cancelled`. |
| `Reading` | `AcceptIoFailed` / `Accepted` | `AcceptIoFailed` returns to `Listening`; `Accepted` stays in `Reading`. |

After an end event, `step` returns `None` and the port is never called again.

### Request classification

`classify_request` accepts only a bounded HTTP/1.0 or HTTP/1.1 request with CRLF line endings, a single request line and a blank line. It rejects a bare LF, a request line that exceeds 4096 bytes including CRLF, and a header block whose terminator would fall beyond 8192 bytes. The method must be `GET`, and the target path must equal the configured redirect path exactly.

For the callback query it percent-decodes names and values and ignores unknown parameters. It then applies these rules:

- a missing `state` is malformed;
- a repeated `code`, `state` or `error` is malformed;
- `error` with a matching state is `Denied`, otherwise `StateMismatch`;
- `code` with a matching state is `Success`, otherwise `StateMismatch`;
- no `code` and no `error` is malformed.

Requests that are malformed, not GET, or on the wrong path are answered with 400, 405 or 404 and the wait continues. A callback that reaches a terminal outcome is answered with the success or failure page.

## Key design decisions

- **Decision logic is pure.** `classify_request` and `WaitMachine` take bytes and events, not sockets. The whole wait can be tested with a scripted port.
- **Every effect is a port.** Socket I/O is `LoopbackPort`, browser launch is `BrowserLauncher`, time is `Clock`, randomness is `Rng`. This follows [Ports and injection](../concepts/ports-and-injection.md).
- **Hand-written, bounded HTTP parsing.** The listener handles one request shape, so a full HTTP server is unnecessary. Limits are fixed: 4096 bytes for the request line, 8192 for the header block.
- **Strict CRLF and version checks.** Requests with bare LF or an unknown HTTP version are rejected instead of guessed at.
- **Static response pages.** The HTML is compiled in and never includes request data, so a hostile `code` value cannot be reflected.
- **State is a secret.** `SecretValue` redacts and zeroizes it, and comparison uses `subtle` after a length check.
- **Keep listening after a non-callback request.** Browsers and users may hit the port with other paths; the session survives and reports the right status code.
- **Deadlines are anchored once.** `TokioLoopbackPort` records `Instant::now()` and the clock value at construction, then maps a wall-clock deadline into a monotonic `Instant`. Later clock changes cannot move an open deadline.
- **No logging dependency.** A test fails if a logging crate enters the resolved graph.

```mermaid
flowchart LR
    subgraph pure["pure"]
        CR["classify_request"]
        WM["WaitMachine"]
    end
    subgraph ports["ports"]
        LP["LoopbackPort"]
        BL["BrowserLauncher"]
        CL["Clock"]
        RN["Rng"]
    end
    LP -->|"bytes and events"| WM
    CR -->|"outcome"| WM
    CL --> WM
    RN --> PK["PKCE and state"]
    WM -->|"response"| LP
```

## Errors

`Error` renders as `code detail` plus `actual=` and `maximum=` when present. `Debug` delegates to `Display`. No rendering contains a verifier, state, authorization code, URL or path.

| Code | Kind | Detail token | Cause |
| --- | --- | --- | --- |
| `oauth.pkce.verifier_invalid` | `Bug` | `length` or `alphabet` | Verifier is not exactly 43 characters, or contains a character outside base64url. |
| `oauth.redirect.path_invalid` | `Bug` | `redirect_path` | Path is empty, over 128 bytes, lacks a leading `/`, or has a disallowed byte. |
| `oauth.listener.bind_failed` | `Transient` | `bind` | The loopback bind failed or returned port 0. |
| `oauth.listener.io_failed` | `Transient` | `accept` | Accept failed, or the port could not drive its runtime. |
| `oauth.listener.runtime_unavailable` | `Bug` | `runtime` | No tokio runtime, or a current-thread runtime, at construction. |
| `oauth.wait.timeout` | `UserActionRequired` | `timeout` | The consent deadline passed. |
| `oauth.wait.cancelled` | `UserActionRequired` | `cancelled` | The cancel closure returned true. |
| `oauth.browser.failed` | `UserActionRequired` | `browser` | The launcher could not open the URL. |
| `oauth.redirect.denied` | `UserActionRequired` | `denied` | The callback carried `error` with a matching state. |
| `oauth.redirect.state_mismatch` | `Integrity` | `state` | The callback state does not match the expected state. |
| `oauth.redirect.malformed` | `Integrity` | `malformed` | The callback lacks a usable `code` or `state`. |

Wrapped `support::Error` values keep their own code, detail token and kind, for example `support.rng.entropy_unavailable` from a failing RNG, `support.clock.invalid_timestamp` from a failing or out-of-range clock, and `support.config.out_of_range` from an out-of-bounds timeout or poll interval. `context()` returns `None` for wrapped errors.

[provider-gdrive](provider-gdrive.md) maps the codes to provider errors (`crates/provider-gdrive/src/error_map.rs:122`): timeout, cancellation and denial become cancelled; browser failure becomes an authorization failure; bind and accept failures become transient; a bad redirect path becomes an invalid authorization URL; every other code becomes internal.

```mermaid
flowchart TD
    E["oauth-kit::Error"] --> WAIT["wait, browser, denied"]
    E --> RED["redirect malformed or state mismatch"]
    E --> LIS["listener bind / accept / runtime"]
    E --> PKCE["pkce verifier"]
    WAIT --> UA["UserActionRequired"]
    RED --> UA
    RED --> I["Integrity"]
    LIS --> T["Transient"]
    LIS --> B["Bug"]
    PKCE --> B
```

## Configuration and features

The crate has no Cargo features and no configuration keys. All tunables are arguments to `default_loopback_port` and `await_callback`.

| Constant | Value | Bound or meaning |
| --- | --- | --- |
| `CONSENT_TIMEOUT_DEFAULT_MS` | 300 000 | `CONSENT_TIMEOUT_MIN_MS` 1 000 to `CONSENT_TIMEOUT_MAX_MS` 3 600 000. |
| `CANCEL_POLL_INTERVAL_DEFAULT_MS` | 250 | `CANCEL_POLL_INTERVAL_MIN_MS` 10 to `CANCEL_POLL_INTERVAL_MAX_MS` 5 000. |
| `REDIRECT_PATH_MAX` | 128 | Maximum redirect path length in bytes. |

Private limits: 32 random bytes for the verifier and the state, 8192 bytes for a request, 4096 bytes for the request line. [provider-gdrive](provider-gdrive.md) stores the timeout and poll interval in `GDriveConfig` and initializes them from the constants above (`crates/provider-gdrive/src/config.rs:76`).

```mermaid
flowchart LR
    C["CONSENT_TIMEOUT_DEFAULT_MS 300000"] --> A["await_callback"]
    B1["1000..=3600000"] --> A
    P["CANCEL_POLL_INTERVAL_DEFAULT_MS 250"] --> D["default_loopback_port"]
    B2["10..=5000"] --> D
    R["REDIRECT_PATH_MAX 128"] --> V["validate_redirect_path"]
    G["GDriveConfig"] --> A
    G --> D
```

## Testing

Run the crate tests with `cargo nextest run -p oauth-kit`.

- `tests/pkce_verifier.rs` and `tests/pkce_s256_challenge.rs` cover generation, byte vectors from `tests/fixtures/pkce_vectors.txt`, the RFC 7636 vector, length and alphabet rejection, and redaction.
- `tests/state_value_and_compare.rs` covers the 43-character state, empty and length cases, bit flips, symmetry and reflexivity, with `proptest`.
- `tests/callback_parse.rs` covers the HTTP and query rules against `tests/fixtures/callback_cases.txt`, plus UTF-8, limit and purity cases.
- `tests/form_decode.rs` covers decoding against `tests/fixtures/form_decode.txt`.
- `tests/redirect_uri.rs` covers the loopback host, path bounds and allowed characters.
- `tests/response_pages.rs` covers status lines, headers, page bodies and the no-reflection rule.
- `tests/wait_decision.rs` covers every `WaitMachine` transition and the stopped-after-end rule.
- `tests/scripted_port_driver.rs` drives the session with a scripted `LoopbackPort`, including wrong path, denial, dropped connection, I/O failure and cancellation.
- `tests/timeout_and_cancel.rs` covers timeout bounds, cancellation before and during the wait, and listener closure.
- `tests/default_loopback_adapter.rs` uses a real multi-thread runtime, real sockets and client threads for success, timeout, partial EOF, cancellation, port refusal and runtime rejection.
- `tests/browser_launcher.rs` covers the launcher port and session closure after a failed open.
- `tests/error_codes_and_kinds.rs` pins every code, kind and detail token, and covers wrapped `support::Error` values.
- `tests/secret_values.rs` covers `SecretValue` redaction, explicit wipe, cloning and length accessors.
- `crates/oauth-kit/src/base64url/tests.rs` covers the unpadded base64url encoder against `tests/fixtures/base64url_vectors.txt`.
- `tests/security_and_dependency_gate.rs` checks redaction, no unsafe, the pinned dependency list, dev-only `test-util` and the absence of logging crates via `cargo tree --locked`.

Helpers are local fakes: `ConstantRng` and `FailingRng`, `FixedClock`, `NormalClock`, `MaxClock`, `RecordingLauncher`, `ScriptedPort` and `SharedPort`.

```mermaid
flowchart LR
    T["integration tests + local fakes"]
    T --> U["pkce, state, form_decode, redirect_uri, response_pages"]
    T --> W["wait_decision, scripted_port_driver, timeout_and_cancel"]
    T --> D["default_loopback_adapter: real sockets, multithread runtime"]
    T --> G["error_codes_and_kinds, secret_values, security_and_dependency_gate"]
    F["fixtures: pkce vectors, callback cases, form decode, base64url, html pages"] --> U
    FA["fakes: ConstantRng, FailingRng, FixedClock, RecordingLauncher, ScriptedPort"] --> W
```

## Gotchas

- The verifier is exactly 43 characters, not the RFC 7636 range of 43 to 128. `challenge_of` rejects lengths above 43 (`crates/oauth-kit/src/pkce.rs:21`). It is not a general RFC 7636 validator; it checks the shape this crate generates.
- The verifier is the base64url text of the random bytes, not the raw bytes. The challenge hashes the text.
- `states_match` returns false when the expected state is empty, so an empty expected state can never match (`crates/oauth-kit/src/state.rs:17`).
- `await_callback` takes the session by value. There is no way to wait twice, and `close_session` is just a drop.
- `default_loopback_port` must be called inside a multi-thread tokio runtime. With no runtime or a current-thread runtime it returns `oauth.listener.runtime_unavailable`. If the adapter is later driven from a current-thread runtime, operations return I/O failure instead of blocking or panicking.
- A client that sends a partial request and closes its write half is dropped without any response. The wait continues and the next connection can succeed.
- The port answers any HTTP request, not only the callback. A wrong path gets 404 and the wait continues; the response has an empty body.
- The response pages are compiled from `tests/fixtures/*.html` (`crates/oauth-kit/src/pages.rs:3`). They ship in the binary but live under the test tree.
- A failed response write is ignored, and a successful callback still returns the code. The user may see a browser error even though the flow succeeded.
- `Error::detail()` returns a `&'static str` token, unlike `credstore`, which returns an enum.
- Timeout and poll validation errors use `support.config.out_of_range`, not an `oauth.*` code. `provider-gdrive` maps unknown codes to an internal provider error.
- The default launcher treats every failure as `oauth.browser.failed`; the underlying error is discarded.

```mermaid
flowchart LR
    A["verifier is exactly 43 chars"] --> A1["challenge_of is not a general RFC 7636 validator"]
    B["states_match rejects an empty expected"] --> B1["empty expected never matches"]
    C["await_callback takes the session by value"] --> C1["cannot wait twice"]
    D["failed response write is ignored"] --> D1["browser may show an error although the flow succeeded"]
    E["timeout and poll errors use support.config.out_of_range"] --> E1["provider-gdrive maps them to internal"]
```
