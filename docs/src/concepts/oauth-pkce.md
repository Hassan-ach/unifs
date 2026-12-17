# OAuth with PKCE

## What it is

This is the sign-in flow that turns a Google account into a stored refresh token and a live provider. The browser handles the password and consent. The app receives an authorization code on a loopback HTTP listener and exchanges it for tokens.

The generic parts live in `oauth-kit`: PKCE material, state, the loopback listener, callback parsing and the wait loop. The Google-specific parts live in `provider-gdrive`: URLs, scopes, token exchange and credentials.

```mermaid
flowchart LR
    A["app connect"] --> OK["oauth-kit<br/>PKCE, state, listener, callback"]
    A --> PG["provider-gdrive<br/>URLs, scopes, token exchange, credentials"]
    OK --> B["browser + loopback"]
    PG --> G["Google token endpoint"]
```

## Why the project uses it

Unifs never sees the account password. It also has no user secret to store beyond a refresh token, and the client secret is not a meaningful secret for an installed app. PKCE is what binds the authorization code to this process, and the `state` value binds the callback to this sign-in attempt.

A loopback listener removes copy-and-paste codes. The app owns a temporary local port, the browser redirects to it, and the app reads the code from the request.

Only the refresh token is persisted. Access tokens stay in memory and are refreshed on demand.

```mermaid
flowchart LR
    A["authorization request"] --> B["code"]
    B -->|code_verifier| C["token exchange"]
    D["state"] -->|matches callback| E["this sign-in attempt"]
    F["loopback port"] -->|redirect_uri| A
    F -->|same URI| C
```

## How it works in Unifs

### The flow

The flow opens a loopback listener before the browser, then waits for one callback.

```mermaid
sequenceDiagram
    participant U as User
    participant A as Unifs
    participant L as Loopback listener
    participant B as Browser
    participant G as Google

    A->>A: 32 random bytes to verifier and state
    A->>L: bind 127.0.0.1:0
    A->>B: open authorization URL
    B->>G: consent
    G-->>B: redirect with code and state
    B->>L: GET /oauth/callback?code=...&state=...
    L-->>A: code after state check
    A->>G: POST /token with code and verifier
    G-->>A: access token, refresh token, expires_in
    A->>A: store refresh token in the OS credential store
```

1. `GDriveFactory::authorize` generates the PKCE verifier, its S256 challenge, and the state value.
2. `default_loopback_port` creates the port object; `begin_loopback` binds `127.0.0.1:0` and builds `http://127.0.0.1:<port>/oauth/callback`.
3. The authorization URL is validated as a browser URL and handed to `AuthHost::open_url`, which the core implements with the `Browser` port.
4. `await_callback` waits for the redirect, checks the path, method, `code` and `state`, and returns the code.
5. The code, verifier, redirect URI, client id and client secret are posted to the token endpoint.
6. The access token is used once to read `/drive/v3/about`; the display identifier comes from `emailAddress`, then `displayName`, then `permissionId`.
7. The refresh token is encoded as a `CredentialBlob` and returned as `Credentials`.

### Authorization URL parameters

Google's authorization endpoint is `https://accounts.google.com/o/oauth2/v2/auth`. The factory appends:

| Parameter | Value |
| --- | --- |
| `client_id` | `gdrive.client_id` from configuration. |
| `redirect_uri` | `http://127.0.0.1:<ephemeral port>/oauth/callback`. |
| `response_type` | `code`. |
| `scope` | `https://www.googleapis.com/auth/drive.file`. |
| `access_type` | `offline`. |
| `prompt` | `consent`. |
| `code_challenge` | Base64url SHA-256 of the verifier. |
| `code_challenge_method` | `S256`. |
| `state` | 32 random bytes, base64url. |

`prompt=consent` forces a refresh token on every authorization; Google otherwise omits it on repeat consent.

`redirect_path` defaults to `/oauth/callback`. A path must start with `/`, be at most 128 bytes, and contain only ASCII letters, digits, `-`, `.`, `_`, `~` or `/`.

### PKCE and state values

| Item | Value |
| --- | --- |
| Random input | 32 bytes from the injected `Rng`. |
| Verifier | Base64url without padding: 43 characters. |
| Verifier alphabet | ASCII letters, digits, `-`, `_`. |
| Challenge | Base64url without padding of SHA-256 of the verifier: 43 characters. |
| Method | `S256` only. `plain` is not implemented. |
| State | 32 random bytes, base64url: 43 characters. |
| State comparison | Constant time; empty or length-mismatched values fail. |

The verifier is a `SecretValue`. `Debug` prints `[redacted]`, and the buffer is zeroized on drop.

### The loopback listener

`LoopbackPort` is a trait with bind, accept, read, write, close-connection and close-listener operations. `TokioLoopbackPort` is the production implementation.

```mermaid
stateDiagram-v2
    [*] --> Listening
    Listening --> Reading: Accepted
    Reading --> Listening: wrong path, non-GET or malformed request
    Reading --> [*]: success, denied, state mismatch or malformed callback
    Listening --> [*]: deadline, cancelled or accept error
    Reading --> [*]: deadline or cancelled
```

| Rule | Value |
| --- | --- |
| Bind address | `127.0.0.1`, port `0`; the OS assigns the port. |
| Consent timeout | Default 300,000 ms; allowed 1,000 to 3,600,000 ms. |
| Cancel poll | Default 250 ms; allowed 10 to 5,000 ms. |
| Request size cap | 8,192 bytes. |
| Request line cap | 4,096 bytes. |
| Accepted method | `GET` only. |
| Accepted path | Exactly `redirect_path`. |

`classify_request` parses the request line and query. It rejects invalid UTF-8, a missing blank line, bare line feeds, a bad HTTP version, a non-GET method, a wrong path, a repeated `code`, `state` or `error` parameter, and malformed percent escapes.

A wrong path, non-GET method or malformed request receives a response and the listener keeps waiting. Any actual callback outcome ends the wait: success, provider denial, state mismatch or malformed callback. A connection that drops without a complete request is ignored.

| Outcome | Page or status |
| --- | --- |
| Success | `200 OK` with the success page. |
| Denied, state mismatch, malformed callback | `400 Bad Request` with the failure page. |
| Wrong path | `404 Not Found`, empty body. |
| Non-GET | `405 Method Not Allowed`, `Allow: GET`. |
| Malformed request | `400 Bad Request`, empty body. |

The listener closes when the session is dropped. `close_session` exists for the error path before the wait starts.

### Token exchange

The exchange posts form fields to `https://oauth2.googleapis.com/token`:

| Field | Value |
| --- | --- |
| `grant_type` | `authorization_code`. |
| `code` | The callback code. |
| `redirect_uri` | The same URI used in the authorization request. |
| `client_id` | Configured client id. |
| `client_secret` | Configured client secret. |
| `code_verifier` | The original verifier. |

The response must contain a non-empty `access_token`, a non-empty `refresh_token` and `expires_in`. A missing refresh token is treated as an internal error, which is why the flow asks for consent every time.

### Credential format and storage

`CredentialBlob` is one version byte `1` followed by canonical CBOR of the refresh-token string. Encoding `"refresh-token-v1"` produces 18 bytes; the golden fixture pins those bytes. A refresh token may be 1 to 4,092 bytes. The resulting credential is 1 to 4,096 bytes, the `provider-api` credential limit.

The blob is stored through `CredStore` in slot `oauth_account(vault_id, account_id)`:

| Part | Value |
| --- | --- |
| Service name | `unifs`. |
| Keyring user | `<vault_id>/oauth/<account_id>`. |
| Logical key | `unifs/<vault_id>/oauth/<account_id>`. |
| Maximum secret | 4,096 bytes. |

Before a vault exists, the slot uses the bootstrap vault id. Vault creation rebinds it to the new vault id.

On Linux, macOS and Windows the production store is `KeyringCredStore`; other targets get `MemoryCredStore`, which does not survive a restart. `probe()` decides whether the store is usable at startup.

### Refresh lifecycle

`restore` decodes the refresh token and builds the provider with no access token. The first API call therefore refreshes.

1. An access token is used while it has more than 60,000 ms left.
2. Otherwise the provider posts `grant_type=refresh_token` with the refresh token, client id and client secret.
3. If Google returns a new refresh token, it is re-encoded and sent to `CredentialUpdate`, which writes the same slot. A failed write fails the refresh with `provider.transient`.
4. A `401` response triggers a refresh, or reuse of a token that another call already refreshed, and one retry. A second `401` returns `provider.auth.expired`.
5. `invalid_grant` from the token endpoint maps to `provider.auth.expired`; other token errors map to `provider.transient`.

`revoke()` posts the refresh token to `https://oauth2.googleapis.com/revoke`. A `429` is `provider.rate_limited`; any other non-2xx is `provider.transient`.

### Error mapping

| `oauth-kit` code | `provider-api` code |
| --- | --- |
| `oauth.wait.timeout` | `provider.cancelled` |
| `oauth.wait.cancelled` | `provider.cancelled` |
| `oauth.redirect.denied` | `provider.cancelled` |
| `oauth.browser.failed` | `provider.authorize.browser_failed` |
| `oauth.listener.bind_failed` | `provider.transient` |
| `oauth.listener.io_failed` | `provider.transient` |
| `oauth.redirect.path_invalid` | `provider.authorize.url_invalid` |
| Anything else | `provider.internal` |

The mapping happens in `map_oauth_error`, so no OAuth code or raw provider text reaches the UI. The wider error scheme is described in [Error model](error-model.md).

### Connection to account setup

`accounts::connect` builds the `AuthHost` from the browser port, the shared `CancelFlag` and the clock. It checks cancellation after authorize and after `account_info`. A cancel seen at either point stores nothing. If the commit fails after the credential was written, the new credential is deleted or the previous one restored. Account roles and the rest of the drive model are described in [Unified virtual drive](unified-drive.md).

The provider must also match the configured factory. A mismatch fails with `app.provider.unsupported`. Client id and secret come from the `[gdrive]` table described in [Configuration](configuration.md).

## Where it lives in the code

| Area | Crates and paths |
| --- | --- |
| PKCE verifier and challenge | `crates/oauth-kit/src/pkce.rs` |
| State generation and comparison | `crates/oauth-kit/src/state.rs` |
| Secret value | `crates/oauth-kit/src/secret.rs` |
| Base64url encoding | `crates/oauth-kit/src/base64url.rs` |
| Size limits | `crates/oauth-kit/src/limits.rs` |
| Browser launcher | `crates/oauth-kit/src/launcher.rs` |
| Redirect path and URI | `crates/oauth-kit/src/redirect.rs` |
| Loopback trait and Tokio port | `crates/oauth-kit/src/port.rs`, `crates/oauth-kit/src/default_port.rs` |
| Session, timeout and callback wait | `crates/oauth-kit/src/session.rs` |
| Request parsing and wait machine | `crates/oauth-kit/src/classify.rs`, `crates/oauth-kit/src/query.rs`, `crates/oauth-kit/src/wait.rs` |
| Response pages | `crates/oauth-kit/src/pages.rs` |
| Error catalog | `crates/oauth-kit/src/error.rs` |
| Google flow, URLs and token exchange | `crates/provider-gdrive/src/factory.rs`, `crates/provider-gdrive/src/config.rs` |
| Access-token refresh and revoke | `crates/provider-gdrive/src/auth.rs`, `crates/provider-gdrive/src/token.rs` |
| Credential blob | `crates/provider-gdrive/src/credential_blob.rs`, `crates/provider-gdrive/src/cbor.rs` |
| Error mapping | `crates/provider-gdrive/src/error_map.rs` |
| Connect orchestration and rollback | `crates/app/src/accounts/connect.rs`, `crates/app/src/accounts/mod.rs` |
| Credential restore and updates | `crates/app/src/state/credentials.rs`, `crates/app/src/state/startup.rs` |
| Credential slots and keyring | `crates/credstore/src/slot.rs`, `crates/credstore/src/store.rs`, `crates/credstore/src/keyring_store.rs` |
| Browser port | `crates/app/src/ports.rs`, `crates/app/src/accounts/mod.rs` |

Crate pages: [oauth-kit](../crates/oauth-kit.md), [provider-gdrive](../crates/provider-gdrive.md), [provider-api](../crates/provider-api.md), [credstore](../crates/credstore.md), [app](../crates/app.md).

Rustdoc: [generate_pkce](../api/oauth_kit/fn.generate_pkce.html), [challenge_of](../api/oauth_kit/fn.challenge_of.html), [generate_state](../api/oauth_kit/fn.generate_state.html), [states_match](../api/oauth_kit/fn.states_match.html), [begin_loopback](../api/oauth_kit/fn.begin_loopback.html), [await_callback](../api/oauth_kit/fn.await_callback.html), [default_loopback_port](../api/oauth_kit/fn.default_loopback_port.html), [LoopbackSession](../api/oauth_kit/struct.LoopbackSession.html), [LoopbackPort](../api/oauth_kit/trait.LoopbackPort.html), [SecretValue](../api/oauth_kit/struct.SecretValue.html), [build_redirect_uri](../api/oauth_kit/fn.build_redirect_uri.html), [CONSENT_TIMEOUT_DEFAULT_MS](../api/oauth_kit/constant.CONSENT_TIMEOUT_DEFAULT_MS.html), [CANCEL_POLL_INTERVAL_DEFAULT_MS](../api/oauth_kit/constant.CANCEL_POLL_INTERVAL_DEFAULT_MS.html), [GDriveFactory](../api/provider_gdrive/struct.GDriveFactory.html), [GDriveConfig](../api/provider_gdrive/struct.GDriveConfig.html), [CredentialBlob](../api/provider_gdrive/struct.CredentialBlob.html), [AuthHost](../api/provider_api/trait.AuthHost.html), [CredStore](../api/credstore/trait.CredStore.html), [CredentialSlot](../api/credstore/enum.CredentialSlot.html).

```mermaid
flowchart TD
    OK["oauth-kit<br/>PKCE, state, listener, wait"] --> PG["provider-gdrive<br/>factory, token, credentials"]
    PA["provider-api<br/>traits and values"] --> PG
    PA --> A["app<br/>connect, credential restore"]
    A --> C["credstore<br/>slot, keyring"]
    A --> P["protocol"]
```

## Rules and invariants

1. The verifier and state are always derived from 32 CSPRNG bytes. Both are `SecretValue`s: redacted in `Debug`, zeroized on drop.
2. The challenge method is always `S256`. A verifier is 43 characters from the base64url alphabet; any other length or character fails with `oauth.pkce.verifier_invalid`.
3. The callback `state` must be non-empty, the same length as the expected state, and equal under constant-time comparison. Otherwise the flow fails with `oauth.redirect.state_mismatch`.
4. The token request always sends the same `redirect_uri` as the authorization request and always sends `code_verifier`.
5. The listener binds only `127.0.0.1`. It never binds `0.0.0.0`, `localhost` or a public interface.
6. Only one authorization attempt uses a listener. A completed callback, a denial, a mismatch or a malformed callback ends the wait and closes the listener.
7. Every non-GET request, wrong path or malformed request is answered and ignored; it cannot complete the flow.
8. Consent timeout and cancel poll interval are validated against their bounds on every call, not only at configuration load.
9. Only the refresh token is persisted. The access token lives in `Auth` memory and is replaced on refresh.
10. A rotated refresh token is written through `CredentialUpdate` before the new access token is used. A failed write fails the refresh.
11. A `401` is retried at most once, after one refresh. A second `401` stops with `provider.auth.expired`.
12. A sign-in cancelled before the credential is stored stores nothing. A failed commit after storage restores the previous credential or deletes the new one.
13. OAuth failures are mapped to `provider-api` codes. Raw OAuth codes and provider text never reach the UI or the event bus.

```mermaid
stateDiagram-v2
    [*] --> Valid
    Valid --> Refreshing: expiry or 401
    Refreshing --> Valid: new access token
    Refreshing --> Persisting: new refresh token
    Persisting --> Valid: CredentialUpdate written
    Persisting --> Failed: write failed
    Refreshing --> Failed: invalid_grant
    Valid --> Failed: second 401
    Failed --> [*]
```

## Limitations and trade-offs

- **The loopback flow needs a browser on the same machine.** There is no device-code flow, no out-of-band code entry and no remote callback.
- **The callback wait blocks a runtime worker.** `await_callback` drives the Tokio listener with `block_in_place` and `block_on`; one sign-in can hold a worker for up to the 5-minute default timeout.
- **A multi-thread Tokio runtime is required.** `default_loopback_port` rejects a current-thread runtime with `oauth.listener.runtime_unavailable`.
- **The redirect URI changes on every sign-in.** The port is ephemeral, so the URI is not fixed. Google's installed-app flow is expected to accept loopback redirects on any port.
- **The client secret is not a security boundary.** It is read from `config.toml` and sent in the token request. For installed apps it is public by design; PKCE protects the code exchange, not a stolen refresh token.
- **Google Drive only.** `oauth-kit` has no Google dependency, but `provider-gdrive` is the only adapter and the only tested flow.
- **The scope is `drive.file`.** Unifs can see and manage only files it creates or that the user opens with it; it cannot browse the rest of the account.
- **Persistence depends on the OS credential store.** Without a working keyring, credentials are unavailable after restart; on targets other than Linux, macOS and Windows the builder uses an in-memory store.
- **Refresh needs network access.** There is no offline mode; the first call after restore always waits for a token refresh.
- **Revocation is best effort at disconnect.** `DisconnectAccount` calls `revoke()` and ignores its failure, then deletes the local credential.
- **The success and failure pages are fixed local HTML.** They are compiled into the binary from test fixtures; they are not customizable.

```mermaid
flowchart TD
    A["sign-in"] --> B["browser on this machine"]
    A --> C["multi-thread Tokio runtime"]
    A --> D["network for token refresh"]
    A --> E["OS keyring for persistence"]
    A --> F["provider-gdrive: the only adapter"]
```
