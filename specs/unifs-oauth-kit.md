# unifs-oauth-kit

Crate specification for the generic OAuth 2.0 helpers of a provider's authorization flow: PKCE with the S256 method, the `state` value, a one-shot loopback redirect listener on 127.0.0.1, the page shown after the redirect, and the browser launcher abstraction with its default implementation. Companion to technical-spec.md sections 2, 3.1, 3.2, 3.3, 4.1, 4.3, 4.4, 4.6, 6.2, 14 and 17 phase 1b. Implements the generic part of technical-spec.md 6.2 and nothing provider-specific. Implements no blueprint section by itself; it supports blueprint.md 3.1 (connect accounts through the provider's authorization flow) and blueprint.md 15.1 (maintained libraries, no custom primitives in the cryptographic sense).

Status of this spec: items marked **provisional** depend on document amendments that are listed in section 14 and are not yet made in the other documents. The amendments are the user's to approve; this crate's spec does not edit them.

---

## 1. Purpose and boundaries

### 1.1 What this crate does

- Creates the PKCE verifier and its S256 challenge from injected randomness (technical-spec.md 6.2).
- Creates and compares the `state` value in constant time (technical-spec.md 6.2).
- Opens a one-shot loopback listener on 127.0.0.1 with an OS-assigned port, and builds the redirect URI from that port (technical-spec.md 6.2).
- Waits for the one redirect the provider expects, bounded by a consent timeout and observing a cancellation check, and returns the authorization code as a secret value (technical-spec.md 6.2).
- Serves the fixed success and failure pages shown in the browser (technical-spec.md 6.2).
- Defines the browser launcher abstraction and its default implementation that opens the system browser (technical-spec.md 4.1, 6.2).

### 1.2 What this crate must never do

- Know any provider name, endpoint, scope, client identifier, token format, token exchange, refresh or revocation (technical-spec.md 6.2, 6.3).
- Make an HTTP request to any remote host, or read or write the credential store, the vault, the database or any configuration file (technical-spec.md 4.1, 6.2; specs/unifs-provider-api.md 2.1).
- Read the operating-system clock or operating-system randomness. Time and random bytes come only from the injected `Clock` and `Rng` of `unifs-support` (technical-spec.md 4.1 rules 1 and 2).
- Re-implement the browser URL rule of specs/unifs-provider-api.md 5.1. The launcher receives URLs that `AuthHost` has already validated (specs/unifs-provider-api.md 4.4).
- Log anything, add a logging dependency, or put a code, verifier, state, redirect URL or provider text into an error or a `Debug` or `Display` rendering (technical-spec.md 4.4; blueprint.md 15.3).
- Expose tokio or any other runtime type in a public signature (technical-spec.md 4.6).
- Use `unsafe`, or `unwrap`, `expect` or `panic` outside tests (technical-spec.md 4.1 rule 5; AGENTS.md).
- Enable `unifs-support`'s `test-util` feature outside dev builds (technical-spec.md 4.1 rule 2).

---

## 2. Place in the workspace

### 2.1 Dependencies

| Direction | Crate | What crosses the boundary |
| --- | --- | --- |
| Depends on (workspace) | `unifs-support` | `Clock`, `Rng`, the support errors that are wrapped (technical-spec.md 3.1; specs/unifs-support.md 2.1, 4.1, 4.2) |
| Depends on (workspace) | `unifs-types` | `ErrorKind` for the kind mapping, and `Timestamp` for deadlines (technical-spec.md 4.3; specs/unifs-types.md 5.3, 7.1). **Provisional:** added by approved Q3; technical-spec.md 3.1 does not yet list it |
| Depended on by | `unifs-provider-gdrive` | Uses the PKCE, state, redirect, wait, page and launcher operations as a library (technical-spec.md 3.1; order.md row 7) |
| Depended on by | `unifs-app` | Uses the default `BrowserLauncher` to build the `AuthHost` it lends to providers (specs/unifs-provider-api.md 4.4). **Provisional:** technical-spec.md 3.1 does not yet list this edge |
| Must not be depended on by | `unifs-provider-api`, `unifs-provider-mock`, `unifs-testkit`, any engine crate other than `unifs-app`, any `unifs-ui-*` | Keeps the provider contract free of OAuth helpers (specs/unifs-provider-api.md 2.1; technical-spec.md 3.2) |

### 2.2 Parent document sections

| Section | Role in this spec |
| --- | --- |
| technical-spec.md 2 (row 26), 3.1, 3.2 | Crate responsibility, edges, dependency rules |
| technical-spec.md 3.3 | Approved external crates (section 10 of this spec) |
| technical-spec.md 4.1 | Injected time, randomness, browser and network-facing ports |
| technical-spec.md 4.3, 4.4 | Error kinds, codes and redaction; no logging |
| technical-spec.md 4.6 | Runtime types stay out of public signatures |
| technical-spec.md 6.2 | The generic scope of this crate |
| technical-spec.md 6.3 | Provider-owned flow details, out of scope here |
| technical-spec.md 7.7 | Secrets wiped after use |
| technical-spec.md 13 | Linux first, three-OS CI |
| technical-spec.md 14, 17 phase 1b | Test layers, coverage floor, first tests |
| specs/unifs-support.md 4.1, 4.2 | Clock and Rng operations used here |
| specs/unifs-types.md 5.3, 7.1 | Timestamp and the nine kinds |
| specs/unifs-provider-api.md 4.4, 5.1, 7.1 | Browser URL rule owned there; the kit does not repeat it |

Out of scope here: technical-spec.md 6.3 (Drive endpoints, scopes, token handling), the provider catalog of specs/unifs-provider-api.md 7.2, and the config table of technical-spec.md 4.5 (the two keys in section 8 are provisional until that table is amended).

---

## 3. Vocabulary

| Term | Meaning |
| --- | --- |
| PKCE verifier | Random secret text of 43 characters from the base64url alphabet, sent in the token request. Never leaves the provider's token exchange (RFC 7636 section 4.1) |
| PKCE challenge | Base64url text, without padding, of the SHA-256 digest of the verifier's ASCII bytes. Sent in the authorization request |
| S256 | The only challenge method this crate produces |
| State | Random secret text of 43 characters from the same alphabet, sent in the authorization request and echoed by the redirect |
| Base64url | The URL-safe alphabet `A`–`Z`, `a`–`z`, `0`–`9`, `-`, `_`, without padding |
| Loopback session | One listening socket bound to 127.0.0.1 with an OS-assigned port, owned by one caller until the wait ends or the session is dropped |
| Redirect path | The path the provider expects on the redirect, supplied by the caller |
| Redirect URI | `http://127.0.0.1:` followed by the decimal port and the redirect path |
| Callback | A GET request to the redirect path whose query the kit can parse |
| Consent timeout | Maximum time from the start of the wait to the end of the wait (section 8) |
| Cancellation check | A caller-supplied source that returns true once the user has aborted. The kit polls it; it is not the provider's `CancelFlag` type (decision B14) |
| Secret value | A wrapper holding bytes that are wiped on drop, redacted in `Debug`, and without `Display` |
| Browser launcher | The abstraction that opens a URL in the system browser |

Terms defined in specs/unifs-support.md 3 and specs/unifs-provider-api.md 3 keep those meanings here.

---

## 4. Public contract

All operations are pure, or take the injected `Clock`, `Rng`, loopback port, cancellation check or browser launcher as explicit inputs. No operation creates a thread, a timer or a runtime of its own. Errors are `oauth_kit::Error` (section 7) unless the row names a support error that is wrapped.

### 4.1 PKCE

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| generate_pkce | Exclusive `Rng` | Verifier (secret value) and challenge (text) | Rng available | Verifier is 43 base64url characters from 32 random bytes. Challenge is S256 of the verifier, 43 characters. Both pass section 5.1 | Support `support.rng.entropy_unavailable`, wrapped | Advances the Rng by 32 bytes |
| challenge_of | Verifier text | Challenge text | Verifier passes section 5.1 | Challenge is the S256 transform in section 5.2 | `oauth.pkce.verifier_invalid` | None |

The verifier text is never returned by any operation other than generate_pkce. The challenge is public and may be shown in a request URL.

### 4.2 State

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| generate_state | Exclusive `Rng` | State (secret value) | Rng available | 43 base64url characters from 32 random bytes | Support `support.rng.entropy_unavailable`, wrapped | Advances the Rng by 32 bytes |
| states_match | Expected state, received state | Boolean | Both are text | True only when the two have equal length and equal bytes. Comparison time does not depend on where a difference is | None | None |

A length difference returns false. Both values are fixed at 43 characters on the success path, so the length rule reveals nothing secret.

### 4.3 Loopback session

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| begin_loopback | Redirect path, cancellation check, loopback port | Loopback session | Path passes section 5.3. Cancellation check is not set | Socket bound to 127.0.0.1 with OS-assigned port 1 to 65535. Redirect URI is available from the session | `oauth.redirect.path_invalid`, `oauth.listener.bind_failed`, `oauth.wait.cancelled` | Binds a listening socket |
| redirect_uri | Session | Redirect URI text | Session is open | Passes section 5.3, uses the bound port, and is the same text `build_redirect_uri` returns for that port and path | None | None |
| build_redirect_uri | Port, redirect path | Redirect URI text | Port is 1 to 65535. Path passes section 5.3 | Passes section 5.3. The host is always 127.0.0.1 | `oauth.redirect.path_invalid` | None |
| validate_cancel_poll_interval | Interval in milliseconds | The same interval | Value passes section 8 | Returns the input unchanged | `support.config.out_of_range` (wrapped) | None |
| await_callback | Session (consumed), expected state, consent timeout, cancellation check, clock | Authorization code (secret value) | Consent timeout passes section 8. Expected state passes section 5.1 | Returns the code only when a callback passes section 6.2 with the expected state. The listener is closed before the operation returns, in every outcome | `oauth.wait.timeout`, `oauth.wait.cancelled`, `oauth.redirect.denied`, `oauth.redirect.state_mismatch`, `oauth.redirect.malformed`, `oauth.listener.io_failed`, `support.clock.invalid_timestamp` (wrapped), `support.config.out_of_range` (wrapped) | Accepts connections, reads and writes bytes on them, closes the listener |
| close_session | Session | None | None | Listener closed. Idempotent. Dropping an open session closes it the same way | None | Closes the listening socket |

Callers that fail after begin_loopback and before await_callback (for example when the browser cannot open) call close_session or drop the session. The redirect URI and the state are never reused by a second session.

### 4.4 Pages and callback classification

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| success_page | none | Fixed page bytes | none | Equals the success fixture of section 12. Contains no input | None | None |
| failure_page | none | Fixed page bytes | none | Equals the failure fixture of section 12. Contains no input | None | None |
| classify_request | Request line and header bytes, expected redirect path, expected state | Request outcome (section 6.2) | Bytes are within the bounds of section 5.4, or are rejected as malformed | Pure decision; no I/O | None | None |

### 4.5 Browser launcher

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| open | URL text | Success | URL was validated by `AuthHost` under specs/unifs-provider-api.md 5.1 | The system browser is asked to open exactly that URL, unchanged | `oauth.browser.failed` | May open the system browser |

The trait has one operation. The default implementation opens the URL with the `open` crate, which passes it as an argument without a shell. Its failure is always `oauth.browser.failed`.

### 4.6 Loopback port (injected port for the wait)

The port is the only place where sockets, time-based waiting and cancellation polling happen. The kit defines the port as a trait. The default implementation is the tokio adapter of this crate. A test implementation is a scripted fake.

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| bind_loopback | none | OS-assigned port number, or a bind failure | none | Socket bound to 127.0.0.1 port 0 | `oauth.listener.bind_failed` | Opens a listening socket |
| accept_until | Deadline, cancellation check | One of: a connection, deadline reached, cancelled, I/O failure | Deadline is a timestamp from the injected clock | The cancellation check is observed at the cancel-poll interval (section 8) while waiting | `oauth.listener.io_failed` | Waits |
| read_request | Connection, deadline, cancellation check | Request bytes up to the blank line, or dropped | Byte limit from section 5.2 | Never returns more than the limit. A connection that reaches the deadline, reaches EOF or fails is dropped | None (dropped is an outcome) | Reads |
| write_response | Connection, bytes | Written, or write failed | Bytes come from section 4.4 | Whole response sent or failure reported | None (failure is an outcome) | Writes |
| close_connection, close_listener | Connection or listener | None | None | Idempotent | None | Closes |

---

## 5. Data and formats

### 5.1 Secret text values

| Value | Length | Alphabet | Source |
| --- | --- | --- | --- |
| Verifier | 43 | base64url | 32 random bytes, section 4.1 |
| Challenge | 43 | base64url | S256 of the verifier, section 5.2 |
| State | 43 | base64url | 32 random bytes, section 4.2 |

The verifier length is inside the RFC 7636 section 4.1 range of 43 to 128 characters. Verifier and state are secret values (section 9). The challenge is public.

### 5.2 Encodings

| Transform | Rule |
| --- | --- |
| Base64url without padding | Standard base64 with `+` replaced by `-`, `/` replaced by `_`, trailing `=` removed. Input of n bytes gives ceil(n × 8 / 6) characters |
| S256 | SHA-256 of the verifier's ASCII bytes, then base64url without padding (RFC 7636 section 4.2) |

### 5.3 Redirect path and redirect URI

| Item | Rule |
| --- | --- |
| Redirect path | 1 to 128 bytes. Begins with `/`. Each byte is an ASCII letter, digit, `-`, `.`, `_`, `~`, or `/` |
| Port | Decimal, 1 to 65535, no leading zeros. Never 0 in a redirect URI |
| Redirect URI | `http://127.0.0.1:` + port + path. The host is always `127.0.0.1`; `localhost` is never produced (RFC 8252 section 7.3) |

The redirect path is caller input. A path that fails the rule returns `oauth.redirect.path_invalid`, and the error carries the length and the 128-byte maximum only, never the path text.

### 5.4 Request bounds

| Item | Bound |
| --- | --- |
| Request line (method, target, version) | At most 4096 bytes including the CRLF |
| Whole request read (request line and headers up to the blank line) | At most 8192 bytes |
| Line ending | CRLF. A bare LF ends no line |
| Accepted HTTP versions | `HTTP/1.0` and `HTTP/1.1` |
| Request body | Never read. The connection is closed after the response |

A request that exceeds a bound, does not end its header block within the read limit, or has no CRLF-terminated request line is answered with 400 and the wait continues.

### 5.5 Callback query fields

| Field | Count | Rule |
| --- | --- | --- |
| `code` | 0 or 1 | Required on success. A repeated `code` is malformed |
| `state` | 0 or 1 | Required on success and on denial. A repeated `state` is malformed |
| `error` | 0 or 1 | Present only on denial. A repeated `error` is malformed. Its value is never kept |
| Any other name | any | Ignored |

A parameter without `=` has an empty value. Names and values are decoded in section 5.6 before they are compared.

### 5.6 Query decoding

Form encoding per RFC 6749 Appendix B. A `+` is a space. `%` followed by two hexadecimal digits is one byte. A `%` not followed by two hexadecimal digits is malformed. The decoded bytes must be valid UTF-8, otherwise the request is malformed.

### 5.7 Response pages and status lines

| Response | Status | Body | Headers |
| --- | --- | --- | --- |
| Success page | 200 | success fixture | `Content-Type: text/html; charset=utf-8`, exact `Content-Length`, `Connection: close` |
| Failure page | 400 | failure fixture | Same |
| Path mismatch | 404 | empty | `Content-Length: 0`, `Connection: close` |
| Method other than GET | 405 | empty | `Content-Length: 0`, `Connection: close`, `Allow: GET` |
| Malformed request line or header block | 400 | empty | `Content-Length: 0`, `Connection: close` |

No response contains a value from the request.

### 5.8 Versioning

No binary format, no version field, no on-disk layout. The kit's text formats are the ones above. Changing a bound or an alphabet is a specification change.

---

## 6. Behavior

### 6.1 Order of the redirect flow

The provider's flow, as this crate supports it, runs in this order. The redirect URI depends on the bound port, so the listener is opened first:

1. Generate the verifier and the challenge (section 4.1) and the state (section 4.2).
2. Begin a loopback session with the redirect path (section 4.3). The port is now known.
3. Build the authorization URL from the redirect URI, the challenge and the state. Its validation belongs to the provider and `AuthHost` (specs/unifs-provider-api.md 4.4).
4. Open the URL through the browser launcher (section 4.5). On failure, close the session and report `oauth.browser.failed`.
5. Await the callback (section 4.3) with the expected state.

The kit never builds the authorization URL itself, because the endpoints and the parameter names belong to the provider (technical-spec.md 6.2, 6.3).

### 6.2 Request classification

A request is classified in the order below. The first matching rule decides. Responses are as in section 5.7.

| # | Condition | Result | Wait continues |
| --- | --- | --- | --- |
| 1 | Request line or header block is malformed or exceeds a bound | 400 | Yes |
| 2 | Method is not GET | 405 | Yes |
| 3 | Path does not equal the redirect path | 404 | Yes |
| 4 | Path matches, query is malformed (section 5.5, 5.6), or `code` is missing when `error` is absent, or `state` is missing | 400 failure page, end with `oauth.redirect.malformed` | No |
| 5 | `error` is present and `state` differs from the expected state | 400 failure page, end with `oauth.redirect.state_mismatch` | No |
| 6 | `error` is present and `state` equals the expected state | 400 failure page, end with `oauth.redirect.denied` | No |
| 7 | `error` is absent and `state` differs from the expected state | 400 failure page, end with `oauth.redirect.state_mismatch` | No |
| 8 | `error` is absent, `state` equals the expected state, `code` is present | 200 success page, end with success | No |

A state check always comes before any use of `code` (rule 5 to 8). A denial is treated as a callback only when its state matches; otherwise it is a state mismatch. The `error` value is discarded.

### 6.3 Wait state machine

The wait has two live states, Listening and Reading, and one end state. Events are processed one at a time in arrival order.

| Current state | Event | Effect | Next state |
| --- | --- | --- | --- |
| Listening | Connection accepted | Read the request | Reading |
| Listening | Deadline reached | Close listener; end with `oauth.wait.timeout` | End |
| Listening | Cancellation observed | Close listener; end with `oauth.wait.cancelled` | End |
| Listening | Accept I/O failure | Close listener; end with `oauth.listener.io_failed` | End |
| Reading | Request bytes complete | Classify (section 6.2) | Per rule |
| Reading | Connection dropped (EOF, read failure, deadline or cancellation during read) | Close connection | Listening, or End when the deadline or cancellation has been reached |
| Reading, classified as keep-waiting | Response written, or write failed | Close connection | Listening |
| Reading, classified as end | Response written, or write failed | Close listener; return the outcome | End |

When a callback ends the wait with success, a failed write of the success page does not change the outcome. The code was received and its state verified, so the result is the code. The failure is not reported anywhere; the provider's own flow reports that the browser did not finish. This is the only error the kit does not report. It is a default decided here, listed in the decision log of section 14 for the user to confirm.

After End no event is processed and no further bytes are read or written. The listener is closed before the operation returns, so a connection to the old port is refused.

### 6.4 Consent timeout and cancellation

- The deadline is the clock reading at the start of await_callback plus the consent timeout. A deadline outside the timestamp bounds of specs/unifs-types.md 5.3 returns the support clock error, wrapped.
- Before binding, begin_loopback reads the cancellation check once. A set check returns `oauth.wait.cancelled` and binds nothing.
- While waiting, the tokio adapter checks the cancellation check at the cancel-poll interval, so a set check is seen within one interval.
- Read and write respect the same deadline and cancellation check. Neither can outlast the consent timeout.

### 6.5 Concurrency and crash points

- A loopback session is owned by one caller. await_callback consumes it, so a second wait on the same session cannot be written.
- The kit has no shared mutable state. Verifier, state and code values are plain owned values.
- The Rng and the clock are exclusively used per call, as specs/unifs-support.md 6.4 states.
- No journal and no durable state exist, so there are no crash points. A crash during the wait leaves nothing behind except the operating system's closed socket. The provider restarts the flow from step 1 of section 6.1.

---

## 7. Errors

### 7.1 Error type

One `thiserror` enum belongs to this crate (technical-spec.md 4.3). It is not a contract implementation, so it defines its own codes. Its context is numeric or a static detail token only. Display and Debug show the code, the detail token and the numeric context, never a code value, verifier, state, URL, path or provider text.

Support errors are wrapped as variants that keep their own codes (`support.rng.entropy_unavailable`, `support.clock.invalid_timestamp`, `support.config.out_of_range`). The kit does not rename or re-kind them.

### 7.2 Kind mapping

| Code | Detail token | Context | Kind |
| --- | --- | --- | --- |
| oauth.pkce.verifier_invalid | `length` or `alphabet` | Actual length | Bug |
| oauth.redirect.path_invalid | `redirect_path` | Actual length and 128 | Bug |
| oauth.listener.bind_failed | `bind` | None | Transient |
| oauth.listener.io_failed | `accept` | None | Transient |
| oauth.listener.runtime_unavailable | `runtime` | None | Bug |
| oauth.wait.timeout | `timeout` | None | UserActionRequired |
| oauth.wait.cancelled | `cancelled` | None | UserActionRequired |
| oauth.browser.failed | `browser` | None | UserActionRequired |
| oauth.redirect.denied | `denied` | None | UserActionRequired |
| oauth.redirect.state_mismatch | `state` | None | Integrity |
| oauth.redirect.malformed | `malformed` | None | Integrity |
| support.rng.entropy_unavailable (wrapped) | support's token | None | Bug |
| support.clock.invalid_timestamp (wrapped) | support's token | None | Bug |
| support.config.out_of_range (wrapped) | support's token | None | UserActionRequired |

Transient for a bind or accept failure lets the caller retry the whole flow. Timeout, cancellation, browser failure and denial are user actions and are never retried blindly (technical-spec.md 4.3, 10.4). Integrity covers a callback that fails a check, following the untrusted-input rule of specs/unifs-types.md 7.3. Bug covers caller mistakes and broken randomness or clocks.

### 7.3 Bus boundary

This crate does not assemble the bus envelope. `unifs-provider-gdrive` maps these codes to the provider catalog of specs/unifs-provider-api.md 7.2 (for example `oauth.wait.cancelled` becomes `provider.cancelled`) and `unifs-protocol` builds the bus context (technical-spec.md 4.3).

---

## 8. Configuration

| Concern | Owner | Detail |
| --- | --- | --- |
| Consent timeout | `unifs-support` `AppConfig` (**provisional**) | Key `oauth.consent_timeout`. 64-bit unsigned, milliseconds. Default 300000. Allowed 1000 to 3600000 inclusive. Passed into await_callback by the caller |
| Cancel-poll interval | `unifs-support` `AppConfig` (**provisional**) | Key `oauth.cancel_poll_interval`. 64-bit unsigned, milliseconds. Default 250. Allowed 10 to 5000 inclusive. Used by the tokio adapter |
| Redirect path | The provider | Caller input under section 5.3 |
| Request, header and path bounds | This spec | Fixed security limits in sections 5.3 and 5.4, not tunable values |
| Verifier and state length | This spec | Fixed at 32 random bytes, section 5.1 |
| config.toml file | `unifs-app` | Reads the two keys; no parser in this crate |

The two keys are provisional because the other documents do not yet list them. The required amendments are in section 14. Until those amendments exist, the spec's values are the defaults above, and no code may read them from anywhere else.

A value supplied to this crate is validated against the bounds above, and an out-of-range value produces `support.config.out_of_range` (wrapped, section 7.2). `validate_cancel_poll_interval` exposes the cancel-poll check; the consent-timeout check runs inside `await_callback`. Validation is not configuration reading: the kit never reads `config.toml`.

---

## 9. Security and privacy

| Rule | Detail |
| --- | --- |
| Verifier | Secret. Wiped on drop. Never displayed, never logged, never placed in an error, never sent except in the token request by the provider |
| State | Secret. Wiped on drop. Compared in constant time |
| Authorization code | Secret. Returned only as a secret value. Wiped on drop. The provider exchanges it and drops it |
| Redirect URL and request target | Never stored, returned, logged or placed in an error. The kit discards the request after classification |
| Provider `error` value | Discarded. No provider text is kept or shown (technical-spec.md 4.3) |
| Pages | Fixed bytes. No request data is reflected, so the pages cannot carry injected markup |
| Listener scope | Bound to 127.0.0.1 only, never a wildcard address. The port is OS-assigned and the listener closes after one wait |
| Request reading | Bounded by section 5.4. Bodies are never read |
| Browser URL | Not re-checked here. `AuthHost` validates it under specs/unifs-provider-api.md 5.1 before the launcher is called. The launcher passes it to `open`, which does not use a shell |
| Logging | None. No tracing dependency (technical-spec.md 4.4) |
| Debug | Secret values render as `[redacted]`. No `Display` impl exists for secret values |
| Zeroization | Verifier, state and code are wiped on drop (technical-spec.md 7.7) |

---

## 10. External crates

| Crate | Role in this crate | Source |
| --- | --- | --- |
| tokio | Default loopback adapter only: TCP listener, timed waits, the cancellation poll. Features limited to what the adapter and its tests use. No tokio type in any public signature | technical-spec.md 3.3 |
| open | Default browser launcher | technical-spec.md 3.3 |
| sha2 | SHA-256 for the S256 challenge | technical-spec.md 3.3 |
| zeroize | Wipe verifier, state and code on drop | technical-spec.md 3.3, 7.7 |
| thiserror | The error enum | technical-spec.md 3.3 |
| base64 | Base64url encoder for section 5.2 | **Approved** under Q2 (A); not in technical-spec.md 3.3 until its list is amended |
| subtle | Constant-time comparison in section 4.2 | **Approved** under Q2 (A); same as above |
| percent-encoding | Percent-decoding in section 5.6 | **Approved** under Q2 (A); same as above |
| unifs-support, unifs-types | Workspace crates in section 2.1 | Workspace |
| proptest | Dev-dependency for property tests | technical-spec.md 3.3 |
| unifs-support `test-util` feature | Dev-dependency only, for the fixed RNG and failing RNG | technical-spec.md 4.1 rule 2 |

Not used: `oauth2` (it draws randomness internally, against technical-spec.md 4.1 rule 2), `secrecy` (zeroize is enough here), `tracing`, `reqwest`, `wiremock` (a server library; the kit's own tests are the server side and use a raw client, decision B19), `rand`, `getrandom`. No other dependency without user approval (AGENTS.md).

---

## 11. Test plan

Ordered micro-features for TDD. Each begins with a failing test, verified for the right reason, and ends with fmt, clippy, nextest and the dependency-rule check. Each uses only behavior from earlier items. Layers follow technical-spec.md 14. Each item cites its spec sections.

| # | Name | Spec section | Layer | Key cases including edges and failures |
| --- | --- | --- | --- | --- |
| 1 | secret_values | 3, 9, 5.1 | unit | Verifier, state and code wrappers: `Debug` is `[redacted]`; no `Display`; explicit wipe leaves the length and zeroes the bytes; dropping wipes |
| 2 | error_codes_and_kinds | 7.1, 7.2 | unit | Every code in section 7.2 maps to its kind; codes are the exact strings; wrapped support errors keep their codes; rendered text of every variant contains no sample secret, URL or path |
| 3 | base64url_no_pad | 5.2 | unit, known-answer | RFC 4648 section 10 vectors with `-` and `_` substitution: empty gives empty; `f` gives `Zg`; `fo` gives `Zm8`; `foo` gives `Zm9v`; `foob` gives `Zm9vYg`; `fooba` gives `Zm9vYmE`; `foobar` gives `Zm9vYmFy`; bytes `FB FF` give `-_8`; no padding in any output |
| 4 | pkce_verifier | 4.1, 5.1 | unit, known-answer | 32 zero bytes give 43 `A`; 32 bytes of 0xFF give 42 `_` followed by `8`; output uses only the alphabet; a fill failure returns the wrapped entropy error and produces no verifier |
| 5 | pkce_s256_challenge | 4.1, 5.2 | known-answer | RFC 7636 Appendix B: verifier `dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk` gives challenge `E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM`; a verifier of 42 or 129 characters is `oauth.pkce.verifier_invalid` with `length`; a character outside the alphabet is `oauth.pkce.verifier_invalid` with `alphabet`; no plain method exists |
| 6 | state_value_and_compare | 4.2, 5.1 | unit, property | State is 43 characters; equal values match; a single flipped bit does not match; a shorter or longer value does not match; empty values do not match; property: match is symmetric and reflexive |
| 7 | redirect_uri | 4.3, 5.3 | unit | Host is `127.0.0.1` and `localhost` never appears; port 1 and 65535 accepted, 0 never produced; path of 1 byte and of 128 accepted, 0 bytes and 129 rejected with `oauth.redirect.path_invalid` and length context only; a path without the leading slash or with a space is rejected |
| 8 | form_decode | 5.5, 5.6 | unit, known-answer | `a+b%20c` gives `a b c`; `%2F` gives `/`; `%4` is malformed; `%G1` is malformed; bytes `%FF` are malformed (not valid UTF-8); a `+` is a space in names and values; decoding is applied before comparison |
| 9 | callback_parse | 5.4, 5.5, 6.2 | unit, known-answer | Each row of section 6.2 with its exact result: GET to the right path with valid query gives the success classification; wrong path gives 404; POST gives 405; a repeated `code` is malformed; a repeated `state` is malformed; `error` with a matching state gives denied; `error` with a different state gives state mismatch; missing `state` is malformed; missing `code` with no `error` is malformed; unknown parameters are ignored; a request line of 4097 bytes gives 400; HTTP/2 version gives 400; a bare LF gives 400 |
| 10 | response_pages | 5.7, 4 | known-answer | Success page equals its fixture byte for byte; failure page equals its fixture; `Content-Length` equals the body length; the pages contain no request data for an input containing script markup; 404, 405 and 400 responses have exact status lines and `Content-Length: 0`; 405 carries `Allow: GET` |
| 11 | wait_decision | 6.3, 6.4 | unit | Every row of the section 6.3 table; after End, every event is ignored and produces no effect; a valid callback received before a deadline event wins; a deadline reached while Reading closes the connection and ends with timeout; a cancellation observed while Listening ends with cancelled; a keep-waiting response returns to Listening |
| 12 | scripted_port_driver | 4.3, 4.6, 6.1 | unit | With a scripted fake port and a stepped fake clock: success returns the code; a wrong path followed by a valid callback succeeds; a denial returns denied and the port is closed; the port is never called after End; a write failure after success still returns the code |
| 13 | timeout_and_cancel | 6.4, 8 | unit | Clock advanced past the deadline with no connection gives timeout; cancellation already set at begin binds nothing and returns cancelled; cancellation set during the wait gives cancelled and closes the listener; a deadline outside the timestamp bounds gives the wrapped clock error; the two config keys are read from the caller's values with their defaults and bounds (section 8) |
| 14 | browser_launcher | 4.5 | unit | The trait is called once with the URL unchanged; a failing fake gives `oauth.browser.failed`; a failed open closes the session, as the caller's contract in section 6.1 requires, and no code is returned |
| 15 | default_loopback_adapter | 4.6, 6.4, 5.4 | integration (localhost) | Bind gives a non-zero port on 127.0.0.1; a raw client sends a valid callback and receives the success page and the code; a 9000-byte header block gives 400 and the wait continues; a client that connects and sends nothing is dropped at the deadline; cancellation is seen within one poll interval; after success a connection to the old port is refused. The deadline is generous, so this test does not rely on short real timeouts |
| 16 | security_and_dependency_gate | 9, 10, 4.4 | security | Rendered `Debug` and `Display` of every value and error contain no sample code, verifier, state or URL; no logging dependency; the dependency rule script accepts only the workspace crates and external crates of section 10; `test-util` is absent from non-dev builds; no `unsafe` |

Coverage: 100% line coverage of the PKCE transform, state comparison, redirect URI rules, query decoding, request classification and the wait decision. At least 85% line coverage for the crate (technical-spec.md 14).

The default browser launcher is covered by a manual smoke test on Linux (section 13). CI does not open a browser.

---

## 12. Fixtures

| Asset | Location | Purpose |
| --- | --- | --- |
| pkce_vectors.txt | crates/unifs-oauth-kit/tests/fixtures/ | RFC 7636 Appendix B pair; the two 32-byte known answers of micro-feature 4 (43 `A`; 42 `_` then `8`) |
| base64url_vectors.txt | crates/unifs-oauth-kit/tests/fixtures/ | RFC 4648 section 10 strings and `FB FF` to `-_8` |
| form_decode.txt | crates/unifs-oauth-kit/tests/fixtures/ | Input and expected output or malformed token, one row per case of micro-feature 8 |
| callback_cases.txt | crates/unifs-oauth-kit/tests/fixtures/ | Request target and expected classification, one row per section 6.2 rule |
| success_page.html, failure_page.html | crates/unifs-oauth-kit/tests/fixtures/ | The two fixed pages; the test compares bytes. Their content is not repeated in this spec |

Test-only fakes live in this crate's test configuration: a scripted loopback port, a stepped clock built from `unifs-support`'s clock, a fill-with-constant Rng for the 0x00 and 0xFF known answers, and a recording browser launcher. The fixed-seed RNG of `unifs-support` is used only where a seeded sequence is needed. No binary golden file exists for this crate.

---

## 13. Done criteria

- Every operation in sections 4.1 to 4.6 is implemented and reachable from the library root or a documented public module.
- All 16 micro-features in section 11 were written red first, now pass, and followed the TDD cycle in AGENTS.md.
- Failing tests were never weakened, skipped or deleted to obtain a green build.
- The default browser launcher has been checked by hand on Linux, once, by opening a test URL. The result is recorded in the commit message.
- Workspace checks pass: cargo fmt, cargo clippy with warnings denied, cargo nextest, cargo deny, cargo audit, coverage at the section 11 floor, and the dependency-rules script.
- No `unwrap`, `expect` or `panic` outside tests; no `unsafe`; no runtime type in a public signature.
- The workspace resolver is version 2, so that dev-only features of `unifs-support` never reach a release build.
- The dependency manifest matches section 10, and the edges match section 2.1, once the provisional amendments in section 14 are approved.
- The spec stays consistent with blueprint.md, technical-spec.md, specs/unifs-types.md, specs/unifs-support.md and specs/unifs-provider-api.md, except for the listed provisional items.

---

## 14. Decision log

| Topic | Decision | Source |
| --- | --- | --- |
| Crate responsibility | PKCE S256, state, one-shot loopback redirect, redirect pages, browser launcher trait and default | technical-spec.md 2 (row 26), 6.2 |
| Provider knowledge | None. No endpoints, scopes, token handling or provider errors | technical-spec.md 6.2 |
| Workspace edges | Depends on support and types; used by provider-gdrive; default launcher used by app | technical-spec.md 3.1; **Q3 (A)** for types; **provisional** for app (see below) |
| Injected time, randomness, browser and listener | Clock and Rng by parameter; launcher and listener port are traits | technical-spec.md 4.1 rules 1 and 2 |
| Verifier | 32 random bytes, 43 base64url characters | B1; technical-spec.md 6.2; RFC 7636 section 4.1 |
| Challenge | S256 only, via sha2 | B2; technical-spec.md 6.2 |
| State | 32 random bytes, 43 characters, constant-time comparison | B3; technical-spec.md 6.2 |
| Redirect | 127.0.0.1 only, OS-assigned port, caller path, never localhost | B4; technical-spec.md 6.2; RFC 8252 section 7.3 |
| Redirect path rule | 1 to 128 bytes, leading slash, safe characters | Default, not overruled (added detail) |
| Port split | Listener is opened first (begin_loopback), then the URL is built and opened, then the callback is awaited. A single wait operation would make the redirect URI unknown when the browser URL is built | Found during drafting; a change to the proposal's flow, approved by "ok" as a consequence of B4 |
| Pure wait logic | Classification and state machine are pure; I/O only in the port | B5; technical-spec.md 4.1 rule 3 |
| Port trait and adapter | Trait in the kit; default adapter on tokio; no tokio type in signatures | B6; technical-spec.md 4.1, 4.6, 3.3 |
| Monotonic anchor | The adapter anchors the injected-clock deadline onto the monotonic timer with `Instant::now()` at construction; the OS wall clock is never read | Refines technical-spec.md 4.1 rule 1: the deadline still comes from the injected `Clock` |
| One callback | The first valid callback ends the wait and closes the listener | B7 |
| Path, method and malformed requests | 404 and 405 continue; malformed requests on the redirect path end with malformed | B7; B12; section 6.2 rules 1 to 4 (refines B7 and B12 for the malformed case) |
| Request bounds | 4096 request line, 8192 whole read, CRLF, no bodies | B8; provider-api 5.1 for the 4096 cap |
| Query decoding | Form encoding, repeated fields rejected, unknown fields ignored | B9; RFC 6749 Appendix B |
| Denial | Ends the wait as user action; provider text discarded; state checked first | B10; technical-spec.md 4.3 |
| Pages | Two fixed pages, no reflected input, exact length, connection closed | B11; technical-spec.md 6.2 |
| Errors | Own `oauth.` codes; nine kinds; support errors wrapped with their codes | B12; technical-spec.md 4.3 |
| Secret values | Verifier, state and code wiped, redacted, no Display | B13; technical-spec.md 4.4, 5.2, 7.7 |
| Zeroize, not secrecy | zeroize only | Default; technical-spec.md 3.3 lists both, and provider-api uses zeroize |
| Cancellation | The kit takes its own check, not `CancelFlag`; provider adapts | B14; technical-spec.md 3.1 |
| Browser URL | Not re-checked; relies on `AuthHost` validation | B15; provider-api 1.2, 4.4, 5.1 |
| Launcher library | `open` crate, no shell | B15; technical-spec.md 3.3 |
| No logging | No tracing dependency, no events | B16; technical-spec.md 4.4 |
| Scope | No storage, config reads, HTTP client or token exchange | B17; technical-spec.md 6.2; provider-api 2.1 |
| No real time in tests | Scripted port and stepped clock; one localhost test with a generous deadline | B18; technical-spec.md 1, 4.1 |
| Test client | Raw TCP client, not wiremock. Deviates from technical-spec.md 17 phase 1b wording (see section 14 amendments) | B19; technical-spec.md 3.3 |
| Test feature | support's `test-util` as dev-dependency only; resolver 2 required | B20; technical-spec.md 4.1 rule 2 |
| Platforms | Linux manual smoke for the launcher; CI on three OSes | B21; technical-spec.md 13, 14 |
| Coverage | 100% on pure logic; 85% crate | B22; technical-spec.md 14 |
| Concurrency | Session consumed by await; no shared mutable state | B23; specs/unifs-support.md 6.4 |
| Consent timeout | Config key `oauth.consent_timeout`, default 300000 ms, range 1000 to 3600000 | **Q1 (A)**; **provisional**. Range is a default chosen here, not shown in the proposal |
| Cancel-poll interval | Config key `oauth.cancel_poll_interval`, default 250 ms, range 10 to 5000 | **Q1 (A)**; **provisional**. Range is a default chosen here, not shown in the proposal |
| Dependencies base64, subtle, percent-encoding | Approved | **Q2 (A)** |
| Dependencies oauth2 and secrecy | Not used | Q2 (C) rejected; default |
| Malformed callback on redirect path | Ends the wait with Integrity, response 400 | Refines B12 (malformed listed as Integrity) and B7 (only path, method and parse problems continue) |
| Write failure after success | Does not change the outcome, is not reported | **Default, decided here.** Reason: the code is received and the state verified. This conflicts with AGENTS.md "never silently swallow errors", and the user should confirm it |
| Accept I/O failure | Ends the wait with Transient | Default |
| Read failure on one connection | Drops that connection and keeps waiting | Default |
| Tests | 16 micro-features, ordered by dependency | Proposal part D, with the split of section 6.1 |

### 14.1 Provisional items and required amendments (not made here)

Each item below must be approved and applied by the user. This spec does not edit those documents (AGENTS.md conflict rule).

| Document | Section | Amendment needed |
| --- | --- | --- |
| specs/unifs-support.md | 5.1, 8, 11 | Add the two keys `oauth.consent_timeout` and `oauth.cancel_poll_interval` with the defaults and ranges of section 8. Update the count of 18 rows and the fixture and tests that depend on it |
| technical-spec.md | 4.5 | Add the same two rows to the config table |
| technical-spec.md | 3.1 | Add `unifs-types` to the `unifs-oauth-kit` row (Q3) |
| technical-spec.md | 3.1 | Add `unifs-oauth-kit` to the `unifs-app` dependency list, for the default browser launcher |
| technical-spec.md | 3.3 | Add `base64`, `subtle` and `percent-encoding` to the external crate list (Q2) |
| technical-spec.md | 17 phase 1b | Replace "loopback with wiremock" with "loopback with a raw client against the kit's listener" (B19) |
| order.md | row 6 | Confirm the phase, since the crate now needs `unifs-types` |
