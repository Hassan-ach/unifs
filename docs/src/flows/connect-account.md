# Connect an account

## Trigger

A connect starts from one of these actions:

- "Connect account" on the first-use screen (`boot-connect`), while no vault exists.
- "Connect account" on the Accounts screen (`accounts-connect`), after unlock.
- "Reconnect" on the Accounts screen (`account-reconnect-<id>`), after a confirmation dialog.
- "Reconnect" beside an account on the interrupted or unlock screen (`boot-reconnect-<id>`). The unlock screen offers it only for an account whose status is `Active`.

Each action submits `Command::ConnectAccount { provider, reconnect_account_id }` with `reconnect_account_id` set to `None` for a new account and to the account id for a reconnect. The provider is the one in `UiPorts`: `Gdrive` in a cloud build, `Local` in a `dev-local-provider` build.

## Steps

1. **`ui-gpui`.** The screen calls `Workspace::connect_account`, `connect_more`, `boot_reconnect` or `reconnect_account`, which submits the command with `Intent::ConnectAccount` or `Intent::ConnectMoreAccount`. The request id is stored in `connect_request`; the first-use, interrupted and Accounts screens use it to show a Cancel button while the request is active.

2. **`ui-gpui` → `protocol`.** `Bus::submit` takes a new `RequestId`, builds a `CommandEnvelope` and submits it. The core registers the operation, sends `RequestEvent::Accepted`, and runs the command alone on the command worker. `commands::execute` routes `ConnectAccount` to `accounts::connect`.

3. **`app`.** Three guards run first. No configured factory returns `app.config.gdrive_missing`. A provider id that differs from `ProviderFactory::identify` returns `app.provider.unsupported`. When a vault id exists but no session is open, the command is refused with `app.vault.locked` unless it reconnects an account that is active in the runtime or in the database. A new connect while locked is therefore refused.

4. **`app` → `provider-gdrive`.** For a new account, `connect_new` calls `GDriveFactory::authorize` through `ConnectHost`, which implements `AuthHost` with the browser port, the operation's cancel flag and the clock. `oauth-kit` generates the PKCE verifier, its S256 challenge and the state value, binds a loopback listener on `127.0.0.1`, and builds the redirect URI with `/oauth/callback`.

5. **`provider-gdrive` → browser.** The authorization URL is built with `client_id`, `redirect_uri`, `response_type=code`, scope `https://www.googleapis.com/auth/drive.file`, `access_type=offline`, `prompt=consent`, `code_challenge` and `state`, and validated as a browser URL. `AuthHost::open_url` passes it to the browser port, which opens the system browser.

6. **`oauth-kit`.** The user signs in and consents. Google redirects to the loopback listener. `await_callback` accepts one request, checks the path, method, `code` and `state`, returns the code, and closes the listener. The consent timeout is a `GDriveConfig` field; its default is 300 seconds.

7. **`provider-gdrive` → Google.** The code, verifier, redirect URI, client id and client secret are posted to the token endpoint. The access token is used once against `/drive/v3/about?fields=storageQuota,user(emailAddress,displayName,permissionId)` to pick the display identifier. The refresh token is encoded as a `CredentialBlob`, and `ProviderFactory::authorize` returns `ConnectedAccount { display_identifier, credentials, provider }`.

8. **`app` → `credstore`.** `connect_new` checks the cancel flag again after authorization and after `account_info`. A display identifier that matches an existing runtime account, a pending account or a database record case-insensitively and after NFC normalization returns `app.account.exists`. Otherwise the core creates a new `AccountId`, chooses the slot `oauth_account(vault_id, account_id)` when a vault exists or `oauth_account(bootstrap_vault_id, account_id)` otherwise, and stores the credential blob there. The provider is restored from the blob with a credential-update sink that writes a rotated refresh token back to the same slot.

9. **`app`, vault exists.** The core builds an `AccountRecord` with status `Active` and role `Secondary`, commits `VaultOp::AccountAdded` as a new change record, updates the projection, inserts the runtime, and broadcasts `AccountStatusChanged` with the new status and role. The terminal event is `CommandResult::AccountConnected { account }`.

10. **`app`, no vault.** The core calls `insert_bootstrap_account`, which stores the bootstrap vault id and the account row, then appends the account to `pending_order` and `pending`. No `AccountStatusChanged` is emitted in this branch. The terminal event is again `CommandResult::AccountConnected { account }`.

11. **`ui-gpui`.** On `Completed(AccountConnected)` the workspace calls `start_boot`, which reloads the session state and the account list. After a connect from first use the list is no longer empty, so the surface becomes `InterruptedOnboarding`. After a connect from the Accounts screen the new row appears with role `Secondary`.

12. **`app`, reconnect.** `reconnect` loads the stored record and applies its own guards: the provider must match, and with a vault the record must be `Disconnected`, have an unrestorable provider, or be repaired while the vault is locked. Without a vault the account must be missing from `pending` or have no bootstrap credential. A refusal is `app.account.not_disconnected`, and a missing record is `app.account.not_found`. Then it authorizes like a new connect, rejects a duplicate identifier other than the account itself, and refuses a different identifier while repairing a locked vault with `app.vault.locked`.

13. **`app` → `credstore`, then `app`.** The previous runtime, pending entry, deferred entry and credential are snapshotted, and a stale bootstrap credential slot is noted. The new credential replaces the slot. The provider is restored and the record is set to `Active` with the new identifier and quota, except in the locked repair case, where only the runtime status changes. With an open session the core commits `AccountUpdated` when the account is already in the vault, or `AccountAdded` when it is not. It then broadcasts `AccountStatusChanged` and returns `AccountConnected`.

14. **`app`, failure after the store.** A failed new connect deletes the credential slot it stored. A failed reconnect restores the previous credential, deletes the slot when there was none, restores any stale bootstrap credential, restores the runtime, pending entry and deferred entry, and returns the error. The provider is never installed on failure.

## Sequence diagram

This shows a new connect from the button to the stored credential and the committed account, with the consent and provider failure branch.

```mermaid
sequenceDiagram
    participant U as User
    participant UI as ui-gpui
    participant B as protocol bus
    participant A as app
    participant O as oauth-kit
    participant G as provider-gdrive
    participant N as Google
    participant K as credstore

    U->>UI: Connect account
    UI->>B: Command::ConnectAccount
    B->>A: accounts::connect
    A->>G: ProviderFactory::authorize
    G->>O: PKCE material, begin_loopback
    G->>U: open authorization URL (Browser port)
    U->>N: sign in and consent
    N-->>O: GET /oauth/callback with code and state
    O-->>G: authorization code
    G->>N: POST /token with code and verifier
    N-->>G: access token and refresh token
    G->>N: GET /drive/v3/about
    N-->>G: account identity
    G-->>A: ConnectedAccount with credential blob
    A->>K: store oauth_account slot
    A->>A: commit AccountAdded when a vault exists
    A-->>UI: AccountConnected and AccountStatusChanged
    UI->>UI: start_boot reloads session and accounts
    alt consent denied, consent timeout, or provider error
        G-->>A: provider.cancelled or another provider error
        A-->>UI: Failed with the provider code
        UI->>U: alert with the catalog message
    end
```

## Failure paths

| Point of failure | Code | What the user sees |
| --- | --- | --- |
| Google Drive is not configured | `app.config.gdrive_missing` | "Google Drive is not configured on this device. Add the client id and secret to config.toml and restart." |
| The provider does not match the configured factory | `app.provider.unsupported` | "This provider is not supported." |
| A new connect while the vault is locked | `app.vault.locked` | "Unlock the vault first." |
| Reconnect of an account that does not exist | `app.account.not_found` | "That account is no longer connected." |
| Reconnect of an account that is not disconnected and can be restored | `app.account.not_disconnected` | "Only a disconnected account can be removed." (the catalog sentence for this code) |
| Reconnect while locked with a different identifier | `app.vault.locked` | "Unlock the vault first." |
| The browser cannot be opened | `provider.authorize.browser_failed` | "The storage provider could not complete the request. Check your connection and try again." |
| The consent page is closed, consent is denied, or consent times out | `provider.cancelled` | The same provider message. The "Connection cancelled. Try again." notice belongs to the in-app Cancel button, not to this case. |
| The loopback listener cannot bind or read | `provider.transient` | The same provider message |
| The authorization URL is rejected | `provider.authorize.url_invalid` | The same provider message |
| The callback state or request is malformed | `provider.internal` | The same provider message |
| The token exchange returns `invalid_grant` | `provider.auth_expired` | The same provider message |
| `/drive/v3/about` fails | `provider.auth_expired`, `provider.quota_exceeded`, `provider.rate_limited`, `provider.transient` | The matching catalog sentence when one exists, otherwise the provider message |
| The display identifier already exists | `app.account.exists` | "That account is already connected." |
| The credential is empty or too long | `provider.credentials.rejected`, `provider.credentials.too_long` | The provider message |
| The credential store fails | `credstore.*` | "The system credential store is unavailable. Check the system keyring." |
| The provider cannot be restored from the new credential | the provider code, for example `provider.transient` | The provider message; the new credential is deleted or the previous one is restored |
| Committing `AccountAdded` or `AccountUpdated` fails | the provider, database or sync code that failed | The matching message; the new credential is deleted or the previous one is restored, and the runtime is not installed |
| The user presses Cancel while the request runs | `app.operation.cancelled` | "Connection cancelled. Try again." The operation registry rewrites the terminal event to this code when the operation was marked cancelled |
| The command bus is full or closed at submit | `protocol.bus.command.full`, `protocol.bus.command.closed` | The catalog message in the screen's alert |
| The request stream ends without a result | `protocol.bus.request_stream.closed` | "An operation ended without a result. Restart the app." |

A provider error reaches the screen as the catalog sentence for its code, else the namespace sentence for `provider`, `credstore`, `db` or `sync`. `AccountConnected` is the only successful terminal event; any other completed result for a connect intent is reported as `protocol.bus.request_stream.closed`.

A secondary account whose credential cannot be restored at startup keeps its database row and appears in the account list, but it has no provider until it is reconnected. A failed new connect leaves no account row and no credential slot. A failed reconnect restores the previous credential, runtime, pending entry and deferred entry, so the account keeps the state it had before the attempt.

## Links

Concepts:

- [OAuth with PKCE](../concepts/oauth-pkce.md)
- [Provider abstraction](../concepts/provider-abstraction.md)
- [Unified virtual drive](../concepts/unified-drive.md)
- [Vault lifecycle](../concepts/vault-lifecycle.md)
- [UI and core message bus](../concepts/ui-bus.md)
- [Ports and injection](../concepts/ports-and-injection.md)
- [Error model](../concepts/error-model.md)
- [Configuration](../concepts/configuration.md)

Architecture and layout:

- [Architecture](../architecture.md)
- [Runtime](../runtime.md)
- [Data layout](../data-layout.md)
- [Glossary](../glossary.md)

Crates:

- [ui-gpui](../crates/ui-gpui.md)
- [app](../crates/app.md)
- [protocol](../crates/protocol.md)
- [provider-gdrive](../crates/provider-gdrive.md)
- [provider-api](../crates/provider-api.md)
- [oauth-kit](../crates/oauth-kit.md)
- [credstore](../crates/credstore.md)
- [types](../crates/types.md)

Key API items:

| Item | Rustdoc |
| --- | --- |
| `Command`, `CommandResult` | [enum.Command.html](../api/protocol/enum.Command.html), [enum.CommandResult.html](../api/protocol/enum.CommandResult.html) |
| `AccountStatusChanged` | [struct.AccountStatusChanged.html](../api/protocol/event/struct.AccountStatusChanged.html) |
| `AppError` | [enum.AppError.html](../api/app/enum.AppError.html) |
| `ProviderFactory`, `AuthHost` | [trait.ProviderFactory.html](../api/provider_api/trait.ProviderFactory.html), [trait.AuthHost.html](../api/provider_api/trait.AuthHost.html) |
| `ConnectedAccount`, `CredentialUpdate` | [struct.ConnectedAccount.html](../api/provider_api/struct.ConnectedAccount.html), [trait.CredentialUpdate.html](../api/provider_api/trait.CredentialUpdate.html) |
| `GDriveFactory` | [struct.GDriveFactory.html](../api/provider_gdrive/struct.GDriveFactory.html) |
| `begin_loopback`, `await_callback` | [fn.begin_loopback.html](../api/oauth_kit/fn.begin_loopback.html), [fn.await_callback.html](../api/oauth_kit/fn.await_callback.html) |
| `CredentialSlot`, `CredStore` | [enum.CredentialSlot.html](../api/credstore/enum.CredentialSlot.html), [trait.CredStore.html](../api/credstore/trait.CredStore.html) |
| `AccountRecord`, `AccountRole` | [struct.AccountRecord.html](../api/types/struct.AccountRecord.html), [enum.AccountRole.html](../api/types/enum.AccountRole.html) |
| `Onboarding`, `Workspace` | [struct.Onboarding.html](../api/ui_gpui/onboarding/struct.Onboarding.html), [struct.Workspace.html](../api/ui_gpui/shell/struct.Workspace.html) |
