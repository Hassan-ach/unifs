# credstore

## Purpose

`credstore` defines the `CredStore` port for storing short secret byte blobs and supplies two adapters: an in-memory store and an OS keyring store. It treats every blob as opaque bytes and does not encrypt, parse or validate the caller's format. It does not choose which credential belongs where, run OAuth flows or manage vault keys. The [app](app.md) crate owns those decisions.

```mermaid
flowchart LR
    APP["app: decides which credential goes where"] --> P["credstore: port for opaque byte blobs"]
    P --> M["MemoryCredStore"]
    P --> K["KeyringCredStore"]
    P -.->|"not here"| X["no encryption, parsing, OAuth flow or vault keys"]
```

## Position in the workspace

The crate depends on [types](types.md) for `VaultId`, `AccountId` and `ErrorKind`, plus `thiserror` and `zeroize`. `Cargo.toml` also declares [support](support.md), but no source file imports it (`crates/credstore/Cargo.toml:22`). The `keyring` dependency is optional, version-pinned and scoped per target OS.

One crate depends on it:

- [app](app.md) holds an `Arc<dyn CredStore>`, stores its key blob and OAuth credentials, and probes the store at startup. [daemon](daemon.md) reaches it through `app`.

The port exists so the core never calls a keyring directly. Tests and headless runs replace the keyring with `MemoryCredStore` and keep the same call path.

```mermaid
flowchart LR
    APP["app: Arc&lt;dyn CredStore&gt;"] --> PORT["CredStore port"]
    APP -->|"startup probe"| PORT
    APP -->|"key blob + OAuth credentials"| PORT
    PORT --> KR["KeyringCredStore: production"]
    PORT --> MEM["MemoryCredStore: tests and headless"]
```

<!-- dependency-graph -->

## Dependency graph

Direct workspace dependencies and dependents, read from the Cargo manifests.

```mermaid
flowchart LR
    support --> credstore
    types --> credstore
    credstore --> app
    app["app"]
    credstore["credstore"]
    support["support"]
    types["types"]
```

## Main types and traits

| Name | Rustdoc | Role |
| --- | --- | --- |
| `CredStore` | [trait.CredStore](../api/credstore/trait.CredStore.html) | Port with `probe`, `store`, `load` and `delete`; requires `Send + Sync`. |
| `CredentialSlot` | [enum.CredentialSlot](../api/credstore/enum.CredentialSlot.html) | Typed address of one secret: vault keys or one OAuth account. |
| `SecretBytes` | [struct.SecretBytes](../api/credstore/struct.SecretBytes.html) | Opaque secret buffer; redacted `Debug`; zeroized on drop. |
| `MAX_SECRET_BYTES` | [constant.MAX_SECRET_BYTES](../api/credstore/constant.MAX_SECRET_BYTES.html) | Upper bound of one stored blob, 4096 bytes. |
| `SERVICE_NAME` | [constant.SERVICE_NAME](../api/credstore/constant.SERVICE_NAME.html) | Keyring service name, `unifs`. |
| `MemoryCredStore` | [struct.MemoryCredStore](../api/credstore/struct.MemoryCredStore.html) | In-memory adapter with unavailable mode and injected faults. |
| `CredStoreOperation` | [enum.CredStoreOperation](../api/credstore/enum.CredStoreOperation.html) | `Probe`, `Store`, `Load` or `Delete`; selects the fault to inject. |
| `KeyringCredStore` | [struct.KeyringCredStore](../api/credstore/struct.KeyringCredStore.html) | OS keyring adapter; behind `os-keyring` on Linux and macOS. |
| `Error` | [struct.Error](../api/credstore/struct.Error.html) | Stable code, `ErrorKind`, detail and optional numeric size context. |
| `ErrorDetail` | [enum.ErrorDetail](../api/credstore/enum.ErrorDetail.html) | Machine-readable cause of an `Error`. |

```mermaid
classDiagram
    class CredStore {
        <<trait>>
        +probe()
        +store(slot, secret)
        +load(slot)
        +delete(slot)
    }
    class CredentialSlot {
        VaultKeys
        OAuthAccount
    }
    class SecretBytes {
        +wipe()
    }
    class MemoryCredStore {
        +unavailable()
        +with_fault(operation)
    }
    class KeyringCredStore
    class CredStoreOperation {
        Probe
        Store
        Load
        Delete
    }
    class Error {
        +code
        +kind
        +detail
    }
    CredStore <|.. MemoryCredStore
    CredStore <|.. KeyringCredStore
    CredStore --> CredentialSlot
    CredStore --> SecretBytes
    MemoryCredStore --> CredStoreOperation
    CredStore ..> Error
```

## How it works

### Addressing

A `CredentialSlot` is one of two shapes: `VaultKeys(VaultId)` or `OAuthAccount { vault_id, account_id }`. The app stores the encoded envelope key blob in the first and the provider credential blob in the second (`crates/app/src/state/keys.rs::CoreState::save_keys`, `crates/app/src/accounts/connect.rs::{connect_new, reconnect}`).

The slot produces two strings:

- `store_user()` is the keyring user name: `{vault_id}/keys` or `{vault_id}/oauth/{account_id}`.
- `logical_key()` is `unifs/` plus that user name.

`MemoryCredStore` keys its map by `logical_key()`. `KeyringCredStore` passes `SERVICE_NAME` as the service and `store_user()` as the user. Both address the same slot, so the formats stay aligned.

The diagram shows one credential slot resolving to a memory map key or a keyring entry, with `SecretBytes` crossing both adapters.

```mermaid
graph TD
    Slot[CredentialSlot] -->|VaultKeys| UserKeys["{vault_id}/keys"]
    Slot -->|OAuthAccount| UserOAuth["{vault_id}/oauth/{account_id}"]
    UserKeys --> MemoryKey["logical_key = unifs/{store_user}"]
    UserOAuth --> MemoryKey
    MemoryKey --> MemoryAdapter["MemoryCredStore: BTreeMap"]
    UserKeys --> KeyringEntry["KeyringCredStore: Entry(SERVICE_NAME, store_user)"]
    UserOAuth --> KeyringEntry
    MemoryAdapter --> SecretBytes["SecretBytes"]
    KeyringEntry --> SecretBytes
```

### Memory adapter

1. `ensure_ready` rejects an unavailable store first, then a fault for that operation.
2. `store` rejects a blob longer than `MAX_SECRET_BYTES`.
3. `store`, `load` and `delete` lock one `BTreeMap` behind a `Mutex`; a poisoned lock becomes `Error::internal_lock`.
4. A replaced or removed value is zeroized before being dropped. `Drop` zeroizes every remaining value.

`Debug` prints only `available` and the fault set. It never prints entries (`crates/credstore/src/memory.rs:23`).

### Keyring adapter

1. `entry_for` builds a `keyring::Entry` from `SERVICE_NAME` and the slot's user name.
2. `store` checks the size bound, then calls `set_secret`.
3. `load` returns `None` for `keyring::Error::NoEntry`.
4. `delete` treats `NoEntry` as success, so deleting twice is safe.
5. `probe` reads a separate entry, service `unifs` and user `__probe__`. A readable value is zeroized; `NoEntry` also counts as available. The probe never writes.

### Error classification

Keyring failures map to three of the crate errors (`crates/credstore/src/keyring_store.rs:8`): no storage access becomes `unavailable`, bad encoding or an ambiguous match becomes `entry_corrupt`, everything else becomes `operation_failed`.

## Key design decisions

- **Typed slots instead of raw strings.** `CredentialSlot` prevents an account credential from being written over a Vault Key slot and gives each backend one formatter.
- **A stable logical key format.** The mapping `unifs/{vault}/keys` and `unifs/{vault}/oauth/{account}` is pinned by a fixture (`crates/credstore/tests/fixtures/credential_keys.txt`). Changing it would orphan credentials already in the OS store.
- **Opaque bytes at the port.** `credstore` cannot enforce a blob format, so crypto and provider code remain the only owners of their encodings.
- **One size bound for both adapters.** 4096 bytes is checked before the backend is touched, so an oversized blob fails the same way in memory and on the keyring.
- **Secrets are redacted and zeroized.** `SecretBytes::Debug` prints `[redacted]`, drop zeroizes the buffer, and error renderings carry only codes and sizes.
- **Faults are part of the memory adapter.** `with_fault` injects one `Transient` failure per operation, which lets app code test degraded keyring behavior without a real keyring.
- **Delete is idempotent.** Absence is not an error, which keeps removal and cleanup paths simple.
- **Probe reads, never writes.** Availability checks must not create entries or mutate the store.

```mermaid
flowchart LR
    S["typed CredentialSlot"] --> L["logical_key: unifs/vault/keys or unifs/vault/oauth/account"]
    L --> F["pinned by fixture"]
    F -->|"rename"| O["stored credentials are orphaned"]
    D["delete"] -->|"NoEntry is success"| I["idempotent cleanup"]
    P["probe"] -->|"read only"| R["never creates entries"]
```

## Errors

`Error` carries a stable code, an `ErrorKind` and an `ErrorDetail`. `Display` is the code alone; the derived `Debug` prints all fields, including code, kind and detail. Only `payload_too_large` carries `actual()` and `maximum()`, and those are numbers, not payload bytes.

| Code | Kind | Detail | Cause | Caller handling |
| --- | --- | --- | --- | --- |
| `credstore.unavailable` | `UserActionRequired` | `Unavailable` | Keyring `NoStorageAccess`, or a store built with `MemoryCredStore::unavailable`. | The app marks the store unavailable and keeps the key blob in memory only. |
| `credstore.payload.too_large` | `Bug` | `PayloadTooLarge` | Blob longer than 4096 bytes. | A caller bug; the blob is not written. |
| `credstore.entry.corrupt` | `Integrity` | `EntryCorrupt` | Keyring `BadEncoding` or `Ambiguous`. | The stored value cannot be used and must be replaced. |
| `credstore.operation.failed` | `Transient` | `OperationFailed` | Any other keyring failure, or an injected fault. | Retry is reasonable. |
| `credstore.internal.lock` | `Bug` | `InternalLock` | A poisoned `MemoryCredStore` mutex. | Subsequent memory calls keep failing; this is a bug. |

`AppError::CredStore` forwards both `code()` and `kind()`, so the code reaches the UI unchanged (`crates/app/src/error.rs:129`). The startup probe only checks `is_ok()` and does not surface the error (`crates/app/src/state/startup.rs:156`). A failed `store` in `save_keys` flips `credstore_available` to false; the key blob stays in memory. A failed `delete` only logs a warning.

```mermaid
flowchart TD
    E["credstore::Error"] --> U["credstore.unavailable"]
    E --> P["credstore.payload.too_large"]
    E --> C["credstore.entry.corrupt"]
    E --> O["credstore.operation.failed"]
    E --> L["credstore.internal.lock"]
    U --> K1["UserActionRequired: keep key in memory"]
    P --> K2["Bug: caller bug"]
    C --> K3["Integrity: replace the value"]
    O --> K4["Transient: retry"]
    L --> K2
```

## Configuration and features

| Feature | Default | Effect |
| --- | --- | --- |
| `os-keyring` | yes | Enables the optional `keyring` dependency and `KeyringCredStore`. |
| `test-util` | no | Exposes `MemoryCredStore::logical_keys()` for tests. |

The keyring backend is built with `sync-secret-service` and `vendored` on Linux and `apple-native` on macOS. There are no configuration keys. The only tunable constants are `MAX_SECRET_BYTES = 4096` and `SERVICE_NAME = "unifs"`.

```mermaid
flowchart LR
    F1["os-keyring, default on"] --> K["keyring dependency + KeyringCredStore"]
    F2["test-util, off"] --> L["MemoryCredStore::logical_keys()"]
    F3["no test-util"] --> X["logical_keys does not compile"]
    K --> B["Linux: sync-secret-service + vendored"]
    K --> M["macOS: apple-native"]
    C["MAX_SECRET_BYTES 4096"] --> S["store bound"]
```

## Testing

Run the crate tests with `cargo nextest run -p credstore`.

- `crates/credstore/src/unit_tests.rs` tests keyring error classification, probe-key collision and entry construction. It compiles only with `os-keyring` on a supported OS.
- `tests/credential_slot_keys.rs` checks slot keys, vault and account accessors, and uniqueness against `tests/fixtures/credential_keys.txt`.
- `tests/memory_store.rs`, `memory_store_delete.rs`, `memory_store_faults.rs`, `memory_store_availability.rs` and `memory_store_size_bound.rs` cover the memory adapter, including idempotent delete, per-operation faults and the 4096-byte bound.
- `tests/port_contract.rs` exercises the shared port contract, `Send + Sync`, concurrent writers, and two `proptest` properties: last write wins and any blob under 4096 bytes round-trips.
- `tests/error_catalog.rs` pins every code, kind, detail and rendering rule.
- `tests/secret_value.rs` covers accessors, redaction and zeroization of `SecretBytes`.
- `tests/security_gate.rs` checks that debug output and errors never render payload bytes, and that the manifest uses only approved dependencies.
- `tests/feature_gate.rs` creates a temporary probe crate with `default-features = false`, runs `cargo check --offline` and asserts that `logical_keys` does not compile.
- `tests/keyring_adapter_surface.rs` checks that `KeyringCredStore` is constructible and `Send + Sync` without touching the OS store.

There is no fake keyring. The adapter's behavior is covered by unit tests on `classify_error`, `entry_for` and the probe key, not by a simulated backend.

```mermaid
flowchart LR
    T["test suite"]
    T --> U["src/unit_tests.rs: keyring classification, probe collision, entry construction"]
    T --> S["credential_slot_keys: fixture"]
    T --> M["memory_store tests: delete, faults, availability, size bound"]
    T --> P["port_contract: Send + Sync, writers, proptest last-write-wins and round-trip"]
    T --> E["error_catalog, secret_value, security_gate, feature_gate, keyring_adapter_surface"]
```

## Gotchas

- `KeyringCredStore` exists only when `os-keyring` is enabled and the target is Linux or macOS. The module is gated at `crates/credstore/src/lib.rs:4`. The default `UnifsAppBuilder` uses it directly (`crates/app/src/builder/mod.rs`); tests and headless runs opt into `MemoryCredStore` through `UnifsAppBuilder::with_credstore`, so their credentials do not survive a restart. The workspace itself only builds on Linux and macOS (`crates/support/src/lib.rs` rejects Windows).
- `logical_key()` is public and is the persistence contract. Renaming it silently loses every stored credential.
- `logical_keys()` is test-only and returns map keys, not values. It is behind `test-util`.
- The probe address is `unifs/__probe__`. A real credential can never use that user name because both slot forms contain a vault ID.
- A poisoned `MemoryCredStore` lock fails every later call with `credstore.internal.lock`; recovery is not attempted.
- `load` copies the stored bytes into a fresh `SecretBytes`. Both copies are zeroized, but the copy exists while the value is alive. `SecretBytes` does not implement `Clone`.
- `SecretBytes::new` accepts any length. The 4096-byte bound is enforced only by the two adapters at `store` time.
- `MemoryCredStore` error precedence is fixed: unavailable beats a fault, and a fault beats a size check.
- `support` is a declared dependency with no imports. The dependency gate test requires the manifest line, so removing it breaks `tests/security_gate.rs`.

```mermaid
flowchart LR
    A["os-keyring off or not Linux/macOS"] --> A1["KeyringCredStore does not exist"]
    B["logical_key is the persistence contract"] --> B1["renaming loses stored credentials"]
    C["poisoned memory lock"] --> C1["every later call fails with internal.lock"]
    D["SecretBytes::new accepts any length"] --> D1["the 4096 bound is enforced only at store"]
    E["support is declared but unimported"] --> E1["removing it breaks security_gate"]
```
