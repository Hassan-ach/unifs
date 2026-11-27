# unifs-credstore

Crate specification for the credential-store port and its operating-system adapter: the trait every engine crate uses to keep unwrapped vault keys and OAuth credentials outside the vault, the keyring-backed adapter, and the deterministic in-memory adapters used by tests. Companion to technical-spec.md sections 3.1, 3.2, 3.3, 4.1, 4.3, 4.4, 7.7, 12.1, 13, 14 and 17 phase 1b. Implements blueprint.md 4.3, 4.9, 12.1, 13.1 step 4, 15.3 and 15.4.

Status: the workspace edge to `unifs-types` is provisional. Technical-spec.md 3.1 lists `unifs-support` as this crate's only workspace dependency; typed vault and account identifiers are required for the storage-key contract, so this spec adds the direct edge and records it in the decision log.

---

## 1. Purpose and boundaries

### 1.1 What this crate does

- Defines the `CredStore` port through which the rest of the core reads, writes and removes credential-store entries (technical-spec.md 4.1 rule 1, 7.7).
- Defines the two credential slots the product owns: the unwrapped vault keys of one vault, and the OAuth credentials of one connected account of that vault (technical-spec.md 7.7; blueprint.md 4.3, 15.3).
- Defines the logical storage-key layout `unifs/<vault_id>/keys` and `unifs/<vault_id>/oauth/<account_id>` (technical-spec.md 7.7).
- Defines the opaque secret byte value that crosses the port, with redacted rendering and zeroization on drop (technical-spec.md 4.4, 7.7; blueprint.md 15.3).
- Provides the operating-system adapter backed by the `keyring` crate, compiled behind a feature that is on by default on Linux, macOS and Windows (technical-spec.md 3.1, 3.3, 13).
- Provides deterministic in-memory adapters for tests: a working store, an unavailable store, and per-operation fault injection (technical-spec.md 4.1 rule 1, 14).
- Reports an unavailable credential store as a typed error with a stable kind, so the caller can fall back to password-at-every-launch without panicking (technical-spec.md 7.7; blueprint.md 4.3).

### 1.2 What this crate must never do

- Parse, decrypt or interpret stored values. Vault keys are a CBOR blob owned by `unifs-crypto`; OAuth credentials are an opaque blob owned by the provider (technical-spec.md 6.1, 7.7).
- Generate, derive or rotate key material, envelopes, recovery keys or OAuth tokens (technical-spec.md 7; blueprint.md 4).
- Store the password, recovery keys, plaintext file contents, local database rows or vault metadata (blueprint.md 15.3; technical-spec.md 7.7).
- Read or write the vault, the SQLite database, configuration files, the filesystem or the network (technical-spec.md 4.1 rule 1).
- Log anything, add a logging dependency, or put credential bytes, keyring platform text or provider text into an error, a `Debug` or a `Display` rendering (technical-spec.md 4.4; blueprint.md 15.3).
- Choose which slot the application uses, when to unlock, or whether fallback mode applies. Those decisions belong to `unifs-app` (technical-spec.md 3.2, 7.7, 12.4).
- Expose tokio or another runtime type in a public signature (technical-spec.md 4.6).
- Use `unsafe`, or `unwrap`, `expect` or `panic` outside tests (technical-spec.md 4.1 rule 5; AGENTS.md).
- Require a real Secret Service, keychain or Credential Manager in the default test run (technical-spec.md 14).

---

## 2. Place in the workspace

### 2.1 Dependencies

| Direction | Crate | What crosses the boundary |
| --- | --- | --- |
| Depends on (workspace) | `unifs-support` | Crate-level conventions and the stable-kind vocabulary it re-exports; no runtime value is stored in this crate (technical-spec.md 3.1; specs/unifs-support.md 4.3) |
| Depends on (workspace) | `unifs-types` | `VaultId`, `AccountId` and the nine `ErrorKind` members (technical-spec.md 3.1, 4.3; specs/unifs-types.md 4.2, 7.1). **Provisional:** technical-spec.md 3.1 does not list this edge |
| Depended on by | `unifs-app` | Composes the OS adapter, owns the fallback decision and passes the port to unlock and account flows (technical-spec.md 3.2, 7.7, 12.1, 12.4) |
| Depended on by | `unifs-provider-gdrive` and `unifs-oauth-kit` consumers through `unifs-app` | Never directly: providers receive credentials from the core as an opaque blob (technical-spec.md 6.1) |
| Depended on by | Test code of engine crates | The in-memory adapters are the default test double (technical-spec.md 4.1 rule 1, 14) |
| Must not be depended on by | `unifs-ui-*` | UI isolation rule (technical-spec.md 3.2 rule 2) |
| Must not depend on | any provider crate, `unifs-crypto`, `unifs-vault`, `unifs-db`, `unifs-storage`, `unifs-sync`, `unifs-testkit` | Ports and adapters; no engine or provider coupling (technical-spec.md 3.2 rules 3 and 4) |

### 2.2 Parent document sections

| Section | Role in this spec |
| --- | --- |
| technical-spec.md 3.1, 3.2 | Crate responsibility, workspace edges and dependency rules |
| technical-spec.md 3.3 | Approved external crates (section 10) |
| technical-spec.md 4.1, 4.3, 4.4 | Injected ports, stable error kinds, redaction and logging bans |
| technical-spec.md 7.7 | Storage keys, opaque key blob, zeroization, unavailable-store fallback, entry size |
| technical-spec.md 12.1 | Disconnect deletes local credentials and never remote data |
| technical-spec.md 13 | Linux first; credential store behind a `cfg`-gated adapter; three-OS CI |
| technical-spec.md 14, 17 phase 1b | Test layers, coverage floor, first tests |
| blueprint.md 4.3, 4.9 | Unwrapped keys live only in the OS credential store; password never stored |
| blueprint.md 12.1, 13.1 | Disconnect and new-device flows that use this port |
| blueprint.md 15.3, 15.4 | Credential security rules and threat model |

Out of scope here: envelope formats and key schedules (technical-spec.md 7.1 through 7.6, 7.8), provider token formats (6.2, 6.3), the fallback user interface (blueprint.md 17), and the configuration table of technical-spec.md 4.5.

---

## 3. Vocabulary

| Term | Meaning |
| --- | --- |
| Credential store | The operating system facility that holds secrets for the user: Secret Service on Linux, Keychain on macOS, Credential Manager on Windows (technical-spec.md 13) |
| Slot | The addressable place for one kind of secret: vault keys of one vault, or OAuth credentials of one account of one vault (section 5) |
| Logical key | The stable text identity of a slot: `unifs/<vault_id>/keys` or `unifs/<vault_id>/oauth/<account_id>` (technical-spec.md 7.7) |
| Service name | The constant first component `unifs` of every logical key |
| Store user | The part of the logical key after the service name; the `keyring` entry's user attribute |
| Secret value | Opaque bytes supplied by the caller; never parsed, rendered or logged by this crate (section 5.3) |
| Availability probe | Read-only attempt to reach the backing store; absence of the probe entry means the store is reachable |
| Unavailable store | A store the process cannot reach at all, for example a Linux desktop without a Secret Service (technical-spec.md 7.7) |
| Operation failure | A reached store that rejected or failed one operation; retryable according to the stable kind |
| In-memory adapter | A deterministic implementation of the port that keeps entries in process memory only (section 4.6) |
| Fault injection | A per-operation switch on the in-memory adapter that makes that operation fail deterministically (section 6.5) |
| Fallback mode | Password-at-every-launch behavior chosen by `unifs-app` after an unavailable-store report (technical-spec.md 7.7; blueprint.md 4.3) |

---

## 4. Public contract

All operations are synchronous trait methods. Errors are `credstore::Error` mapped per section 7. No operation logs, renders a secret, or panics on a backing-store failure.

### 4.1 Port

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| probe | none | success | An implementation is injected by `unifs-app` | success means the backing store answered; it never creates, reads or deletes a product entry | credstore.unavailable, credstore.operation.failed, credstore.entry.corrupt | One read-only query of a reserved probe key |
| store | slot; secret value | success | Secret length is within section 5.4 | The slot's value equals the supplied bytes; a previous value is overwritten and its memory cleared; no other slot changes | credstore.payload.too_large, credstore.unavailable, credstore.operation.failed, credstore.internal.lock | Writes one entry |
| load | slot | present value or absent | none | Present means the stored bytes are returned in a secret value owned by the caller; absent means the slot holds no entry; the slot is not modified | credstore.unavailable, credstore.operation.failed, credstore.entry.corrupt, credstore.internal.lock | One read of one entry |
| delete | slot | success | none | The slot holds no entry afterwards; deleting an absent slot is success; no other slot changes | credstore.unavailable, credstore.operation.failed, credstore.internal.lock | Removes one entry; clears its memory |

`probe` never writes. A load of an absent slot is not an error, because the caller decides what an absent entry means: a first unlock, a cleared store, or a disconnected account (blueprint.md 4.3, 12.1).

### 4.2 Slot construction

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| vault_keys_slot | VaultId | Slot | none | Logical key is `unifs/<vault_id>/keys` | none |
| oauth_account_slot | VaultId; AccountId | Slot | none | Logical key is `unifs/<vault_id>/oauth/<account_id>` | none |
| logical_key | Slot | Text | none | Equals section 5.1 exactly, using the canonical hyphenated lowercase UUID text of the identifiers | none |
| vault_id | Slot | VaultId | none | Returns the vault the slot belongs to | none |

Identifiers are typed, so an empty or malformed identifier cannot reach the port; UUID validation remains in `unifs-types` (specs/unifs-types.md 4.2).

### 4.3 Secret value

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| new | Byte vector | Secret value | Length within section 5.4 is checked by the port, not here | The value owns the bytes | none |
| as_bytes | Secret value reference | Byte slice | none | Returns exactly the supplied bytes; never a copy owned by this crate | none |
| len, is_empty | Secret value reference | Count | none | Equal to the byte count | none |
| zeroize | Mutable secret value reference | none | none | The backing bytes become zero and the value becomes empty | none |
| drop | Secret value | none | none | The backing bytes are zeroed before the allocation is released | none |

`Debug` renders the fixed text of section 9.1. No `Display`, serialization, comparison or hash implementation exists, so a secret cannot be formatted into a message or used as a map key.

### 4.4 In-memory adapter

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| new | none | Available, empty adapter | none | All four port operations succeed against the same address space | none |
| unavailable | none | Unavailable adapter | none | probe, store, load and delete all report credstore.unavailable; no entry is ever created | credstore.unavailable from every operation |
| with_fault | Operation kind | Adapter builder | none | Every call of that operation reports credstore.operation.failed; other operations are unaffected | none |

The adapter is deterministic: identical call sequences produce identical results. It is safe to share across threads. It is the default test double for every crate that needs the port (technical-spec.md 4.1 rule 1).

### 4.5 OS adapter

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| new | none | Adapter | Compiled under the `os-keyring` feature on a supported target | Construction performs no I/O | none |
| port operations | as section 4.1 | as section 4.1 | A reachable OS store for success | Entries live under the service name and store user of section 5.1 | section 7 catalog |

Construction never contacts the store, so an application can build the adapter before the user asks to unlock. Reachability is decided by `probe` or by the first real operation. Unsupported targets get no OS adapter at all; `unifs-app` then uses fallback mode.

### 4.6 Threading

`CredStore` requires `Send + Sync`; adapters are shared across worker threads. The in-memory adapter serializes access with a mutex and never blocks on I/O. The OS adapter performs blocking OS calls; callers that must not block their runtime dispatch it to a blocking worker (technical-spec.md 4.6 keeps runtime types out of this crate).

---

## 5. Data, keys and formats

### 5.1 Storage-key layout

| Slot | Logical key | Service name | Store user |
| --- | --- | --- | --- |
| Vault keys of a vault | `unifs/<vault_id>/keys` | `unifs` | `<vault_id>/keys` |
| OAuth credentials of an account | `unifs/<vault_id>/oauth/<account_id>` | `unifs` | `<vault_id>/oauth/<account_id>` |

Identifiers are the canonical hyphenated lowercase UUID text of `unifs-types`. The layout is a durable identity: renaming the service or the suffixes would orphan every existing entry, so both are constants and not configuration (section 8).

### 5.2 Reserved probe key

The OS adapter uses service name `unifs` and store user `__probe__` for the availability probe. The key is reserved: no product slot can produce it because every product store user starts with a UUID. The probe reads; it never writes or deletes.

### 5.3 Value format

Values are opaque byte strings with no header, version, compression or encoding added by this crate. The vault-keys value is the CBOR blob of technical-spec.md 7.7 produced by `unifs-crypto`. The OAuth value is the provider-owned opaque credential blob of technical-spec.md 6.1. This crate never inspects either.

### 5.4 Size bound

A secret value is at most 4096 bytes. The bound keeps entries small across platforms that limit entry size (technical-spec.md 7.7) and is a structural constant, not a tunable. The bound is checked before any store call; an oversized value produces credstore.payload.too_large and nothing is written. Zero-length values are accepted by the port; the core never produces one.

### 5.5 Versioning

There is no stored format version. The logical keys and raw value bytes are the format. Changing the layout or adding a prefix requires a migration in `unifs-app` and an amendment to this spec; silent changes are forbidden (AGENTS.md binary-format rule).

---

## 6. Behavior

### 6.1 Store

1. Reject a value longer than the section 5.4 bound.
2. Compute the logical key and write the bytes to the slot.
3. An existing value is replaced atomically from the caller's point of view; its memory is cleared.

A failed store leaves the previous value in place where the backing store guarantees atomic replacement; where it does not, the caller treats the slot as unknown and re-stores on the next unlock. The port never reports partial success.

### 6.2 Load

1. Compute the logical key.
2. Return absent when the backing store reports no entry.
3. Return the bytes wrapped in a secret value otherwise; the caller zeroizes it after use (technical-spec.md 7.7).

A corrupt stored value is credstore.entry.corrupt. It is never silently treated as absent, because that would discard a possibly recoverable key blob and force an unnecessary password prompt.

### 6.3 Delete

1. Compute the logical key.
2. Remove the entry and clear its memory.
3. Deleting an absent slot is success, so disconnect and cleanup flows are idempotent (technical-spec.md 12.1; blueprint.md 12.1).

### 6.4 Availability

- `probe` succeeds when the store answers, including when it answers "no such entry" for the reserved probe key.
- An unreachable store reports credstore.unavailable with kind UserActionRequired. The caller falls back to password-at-every-launch and explains why (technical-spec.md 7.7).
- A reached store that fails an individual call reports credstore.operation.failed with kind Transient. Retry policy is the caller's (specs/unifs-support.md 6.2).
- Availability is never cached by this crate. Each operation asks the backing store, so a user who starts a Secret Service after launch is picked up on the next call.

### 6.5 Fault injection

The in-memory adapter distinguishes two failures. Availability set to unavailable reproduces a missing store and reports the unavailable code for all four operations. A per-operation fault reproduces a reached-but-failing store and reports the operation-failed code only for that operation. Both are deterministic and independent of wall-clock time.

### 6.6 Concurrency and crash points

- In-memory entries are guarded by a mutex; a poisoned mutex reports credstore.internal.lock instead of propagating a panic.
- The OS adapter delegates atomicity to the platform store. A crash between two port calls loses nothing that the previous call reported as committed.
- There is no journal here. Key and envelope journals belong to `unifs-crypto` and `unifs-vault` (technical-spec.md 7.8).

### 6.7 No logging

The crate has no logging dependency and emits nothing. Error values carry static codes only. Secrets exist only in the caller's secret value, in the in-memory adapter's guarded entry map, and transiently inside the OS call.

---

## 7. Errors

### 7.1 Error type

One `thiserror` enum-backed error value belongs to this crate (technical-spec.md 4.3). It carries a stable code, one of the nine stable kinds, a static detail token, and optional numeric context limited to the actual and maximum size of section 5.4. It never carries secret bytes, keyring platform text, provider text, slot values or free-form user text.

### 7.2 Catalog

| Situation | Code | Stable kind |
| --- | --- | --- |
| Backing store cannot be reached | credstore.unavailable | UserActionRequired |
| Secret value longer than the section 5.4 bound | credstore.payload.too_large | Bug |
| Stored value cannot be decoded by the backing store, or matches more than one entry | credstore.entry.corrupt | Integrity |
| Reached store failed a probe, store, load or delete call | credstore.operation.failed | Transient |
| In-memory adapter mutex was poisoned | credstore.internal.lock | Bug |

Codes are permanent and are never renamed (specs/unifs-types.md 7.3 convention; technical-spec.md 4.3).

### 7.3 Kind mapping rationale

- Unavailable uses UserActionRequired because only the user can start, unlock or install the credential service, and the product falls back to password-at-every-launch meanwhile.
- Oversize uses Bug because the blob is produced by this product and the bound is documented; exceeding it is a producer defect, not a user input error.
- Corrupt uses Integrity because stored bytes failed the backing store's own decoding or matched ambiguously.
- Operation failure uses Transient so ordinary retry policy applies.
- Poisoned memory uses Bug because a panic occurred in this process.

### 7.4 OS backend classification

| keyring condition | Code |
| --- | --- |
| no storage access | credstore.unavailable |
| no entry | success for delete and probe; absent value for load |
| bad encoding, ambiguous match | credstore.entry.corrupt |
| platform failure, invalid or over-long attribute, unknown future variant | credstore.operation.failed |

Platform text is discarded; only the code crosses the boundary. No `source` chain is exposed, so a later `Display` of the error cannot leak library diagnostics.

### 7.5 Bus boundary

This crate does not assemble the three-field bus error envelope. `unifs-protocol` maps code and kind and builds context without secrets (technical-spec.md 4.3).

---

## 8. Configuration

| Concern | Owner | Detail |
| --- | --- | --- |
| Service name, slot suffixes, probe user | `unifs-credstore` | Durable identity from section 5; not configurable |
| Secret size bound | `unifs-credstore` | Structural bound of section 5.4; not a config.toml value |
| Choice of OS adapter and feature | Build and `unifs-app` | `os-keyring` is on by default on supported targets; unsupported targets compile without it |
| Fallback to password-at-every-launch | `unifs-app` | Triggered by credstore.unavailable (technical-spec.md 7.7) |
| Retry of credstore.operation.failed | Caller through `unifs-support` policy | Kind Transient (specs/unifs-support.md 6.2) |
| Which vault and account use a slot | `unifs-app` / engine flows | This crate only formats the typed identifiers |

No technical-spec.md 4.5 parameter is read by this crate, so no `AppConfig` field is added. The service name cannot be a configuration value without orphaning existing entries.

---

## 9. Security and privacy

### 9.1 Rendering rules

| Value | `Debug` | `Display` |
| --- | --- | --- |
| Secret value | exactly `[redacted]` | not implemented |
| Slot | identifiers, which may be logged (technical-spec.md 4.4) | not implemented |
| Error | code, kind and static detail | the stable code only |
| In-memory adapter | no entry values | not implemented |

The secret value's `Debug` never includes its length or a prefix, so a log line cannot narrow a guess. Errors never hold a secret, so formatting an error cannot leak one even after a future code change adds context.

### 9.2 Memory

- Secret values zeroize on drop and on explicit zeroize (technical-spec.md 7.7; blueprint.md 15.3).
- The in-memory adapter zeroizes an overwritten value, a deleted value and every remaining value when the adapter is dropped.
- The OS adapter hands the caller's slice to the platform library and receives a fresh byte vector that is immediately wrapped in a secret value; the temporary probe read is zeroized.
- No secret is cloned by this crate except the single copy returned by `load` and the single copy stored by an adapter.
- No secret enters a fixture, a test name or an assertion message.

### 9.3 Forbidden content

Passwords, recovery keys, plaintext file contents, database contents and vault metadata are never stored through this port (blueprint.md 15.3; technical-spec.md 7.7). OAuth tokens are allowed only in the OAuth slot, as the provider-owned opaque blob (technical-spec.md 6.1).

### 9.4 Threat boundary

The port protects against accidental persistence in SQLite, configuration files or the vault, and against secret leakage through logs and error rendering. It does not protect against a compromised device while the store is unlocked, which is outside the product's threat model (blueprint.md 15.4).

### 9.5 Test gate

A security test formats every secret value, every slot, and every error catalog entry and asserts that no secret byte sequence, probe value or platform text appears. A dependency gate asserts the manifest matches section 10 and that the crate uses no `unsafe`.

---

## 10. External crates

| Crate | Role in unifs-credstore | Source |
| --- | --- | --- |
| thiserror | Stable-code error value | technical-spec.md 3.3 |
| zeroize | Secret-value and in-memory-entry clearing | technical-spec.md 3.3 |
| keyring (optional, feature `os-keyring`, default on) | OS credential-store adapter | technical-spec.md 3.3 |
| unifs-types | Vault and account identifiers, stable error kinds | technical-spec.md 3.1, 4.3 |
| unifs-support | Crate conventions and kind vocabulary | technical-spec.md 3.1 |

Linux uses the `keyring` Secret Service backend with its vendored libdbus, so building does not require system DBus headers. macOS uses the native Keychain backend and Windows uses the native Credential Manager backend through target-specific features. No `secrecy` dependency is added: the secret-value type here is a minimal byte owner with redacted rendering and zeroization, and callers that need the `secrecy` ergonomics can wrap it on their side. No `tracing` dependency is added because this crate must never log. No other dependency without user approval (AGENTS.md).

### 10.1 Feature and target gate

- Feature `os-keyring` is enabled by default and enables the optional `keyring` dependency.
- The adapter module is compiled only for Linux, macOS and Windows; on any other target the crate exposes the port and the in-memory adapters only.
- If a target cannot build the OS backend, `unifs-app` compiles without `os-keyring` and uses fallback mode. The default test suite never constructs the OS adapter against a live store, so it passes without a Secret Service (technical-spec.md 14).

---

## 11. Test plan

Ordered micro-features for TDD, each starting with a failing test verified for the right reason and ending with fmt, clippy, nextest and the dependency-rule check. Layers follow technical-spec.md 14.

| # | Name | Spec section | Layer | Key cases including edges and failures |
| --- | --- | --- | --- | --- |
| 1 | credential_slot_keys | 4.2, 5.1 | unit, known-answer | Both slot kinds produce exact logical keys; canonical UUID text; uppercase input identifiers impossible through typed IDs; distinct vaults and accounts never collide |
| 2 | secret_value_redaction | 4.3, 9.1 | unit, security | Debug is exactly `[redacted]` and contains no byte text or length; no Display; as_bytes, len and is_empty agree; empty value allowed |
| 3 | secret_value_zeroize | 4.3, 9.2 | unit | Explicit zeroize clears every byte; drop path covered by the zeroize-on-drop test double; zero-length value zeroizes trivially |
| 4 | error_catalog | 7.1, 7.2 | unit, known-answer | Every code string exact; every kind exact; size error carries actual and maximum only; display is the code; no secret field exists |
| 5 | memory_store_round_trip | 4.4, 6.1, 6.2 | unit | Store then load returns equal bytes; overwrite replaces; two slots are independent; load of a fresh adapter is absent; empty value round-trips |
| 6 | memory_store_delete | 6.3 | unit | Delete removes; second delete succeeds; delete of an absent slot succeeds; other slots survive |
| 7 | memory_store_size_bound | 5.4, 7.2 | unit | 4096 bytes accepted; 4097 rejected with credstore.payload.too_large; rejected store leaves no entry; zero bytes accepted |
| 8 | memory_store_unavailable | 4.4, 6.4, 7.4 | unit | probe, store, load and delete each report credstore.unavailable; kind is UserActionRequired; no entry is created by the failed calls |
| 9 | memory_store_fault_injection | 4.4, 6.5, 7.4 | unit | Each operation kind faults independently; code is credstore.operation.failed and kind Transient; other operations still succeed |
| 10 | port_contract | 4.1, 4.6 | unit, property | A generic contract function passes for the in-memory adapter; the trait is usable as a shared trait object across threads; alternating stores and loads preserve the last value |
| 11 | keyring_entry_mapping | 4.5, 5.1, 5.2 | unit | Store users for both slots and the probe are exact; product slots never collide with the probe; classification of every backend condition from section 7.4 |
| 12 | adapter_feature_gate | 4.5, 10.1 | build, security | With the default feature the OS adapter type exists and is sendable and shareable; without the feature the crate builds with the port and in-memory adapters only; no test contacts a live store |
| 13 | secret_leak_gate | 9.5 | security | Formatting secrets, slots and every error exposes no secret bytes or platform text; fixture files contain no secret material |
| 14 | dependency_and_manifest_gate | 10, 13 | unit | Manifest dependencies and features match section 10; crate forbids unsafe; no logging dependency is present |

Coverage: full line coverage on slot formatting, secret rendering and zeroization, the in-memory adapter and error mapping; at least 85% line coverage for the crate overall (technical-spec.md 14).

---

## 12. Fixtures

| Asset | Location | Purpose |
| --- | --- | --- |
| credential_keys.txt | crates/unifs-credstore/tests/fixtures/ | Known-answer rows for the two slot kinds: slot kind, vault id, account id or a placeholder, and the expected logical key |

Fixture rows use fixed UUID literals only; they contain no credentials and no key material. Error codes and kinds are asserted from table rows in the test source, mirroring the catalog of section 7.2, so a code change fails a test instead of silently changing the fixture. There are no binary golden files: the crate owns no encoded format beyond the raw-byte value of section 5.3.

---

## 13. Done criteria

- Every operation in sections 4.1 through 4.6 and the error catalog of section 7.2 are implemented and reachable from the library root.
- All 14 micro-features in section 11 were written red first, now pass, and followed the TDD cycle in AGENTS.md.
- Failing tests were never weakened, skipped or deleted to obtain a green build.
- `cargo fmt --all`, clippy with warnings denied, nextest, the dependency-rules script and cargo deny pass; the coverage floor of section 11 is met.
- No `unwrap`, `expect` or `panic` outside tests; no `unsafe`; no I/O outside the OS adapter and no runtime type in the crate.
- Default tests pass on this host without a real Secret Service; the OS adapter is compiled here and its pure mapping code is tested without contacting the store.
- Dependency manifest matches section 10; the provisional `unifs-types` edge is recorded in the decision log.
- The spec is consistent with blueprint.md, technical-spec.md, specs/unifs-types.md and specs/unifs-support.md.

---

## 14. Decision log

| Topic | Decision | Source |
| --- | --- | --- |
| Crate responsibility | `CredStore` port, keyring adapter, in-memory adapters, credential slots and secret value | technical-spec.md 3.1, 4.1, 7.7 |
| Workspace edges | Depends on `unifs-support` and `unifs-types`; the types edge is provisional because 3.1 lists only support | technical-spec.md 3.1; autonomous delivery policy |
| Slot identity | Typed `VaultId` and `AccountId`, so malformed identifiers cannot reach the store | Default from specs/unifs-types.md 4.2 |
| Slot set | Exactly the vault-keys slot and the per-account OAuth slot of technical-spec.md 7.7; no generic key-value slot | technical-spec.md 7.7 |
| Storage keys | `unifs/<vault_id>/keys` and `unifs/<vault_id>/oauth/<account_id>`, mapped to service name `unifs` plus a store user | technical-spec.md 7.7 |
| Probe key | Reserved service user `__probe__`, read-only, never created by the product | Default |
| Value format | Opaque raw bytes, no prefix or version added by this crate | technical-spec.md 6.1, 7.7 |
| Size bound | 4096 bytes, structural constant, checked before the store call | technical-spec.md 7.7 |
| Empty value | Accepted by the port but never produced by the core | Default |
| Absent entry on load | Not an error; absence is meaningful to the caller | blueprint.md 4.3; technical-spec.md 12.4 |
| Delete idempotence | Deleting an absent slot succeeds | technical-spec.md 12.1 |
| Unavailable mapping | UserActionRequired, so the caller falls back to password-at-every-launch and tells the user | technical-spec.md 7.7 |
| Operation failure mapping | Transient; the caller applies retry policy | specs/unifs-support.md 6.2 |
| Corrupt entry mapping | Integrity, never silently absent | Default |
| Oversize mapping | Bug, because the blob is produced by this product | Default |
| OS backend | `keyring` with Secret Service on Linux, Keychain on macOS, Credential Manager on Windows | technical-spec.md 3.3, 13 |
| Linux backend build | Vendored libdbus, so no system DBus headers are needed | technical-spec.md 13, 14 |
| Adapter construction | Infallible and I/O-free; reachability is discovered by probe or the first operation | Default |
| Feature gate | `os-keyring` on by default; adapter compiled only on the three supported targets; fallback remains available | technical-spec.md 7.7, 13 |
| In-memory adapters | Public, deterministic, zeroizing, with availability and per-operation fault injection | technical-spec.md 4.1 rule 1, 14 |
| Lock poisoning | Internal-lock error with kind Bug; never a panic | technical-spec.md 4.1 rule 5 |
| Error surface | Stable code, kind, static detail, optional numeric size context; no `source` chain and no platform text | technical-spec.md 4.3, 4.4 |
| Redaction | Secret Debug is exactly `[redacted]`; no Display, clone, comparison, serialization or hashing | technical-spec.md 4.4 |
| Logging | No logging dependency and no emissions | technical-spec.md 4.4 |
| Configuration | No config.toml parameter; the key layout is durable identity | technical-spec.md 4.5 |
| Test double default | In-memory adapter; no test contacts a real Secret Service | technical-spec.md 14 |
| Fixtures | One text fixture for logical keys; error catalog asserted in test source | technical-spec.md 14 |
| Coverage | Full on slot, secret, memory and error paths; at least 85% overall | technical-spec.md 14 |
| No `secrecy` | The crate owns a minimal zeroizing byte wrapper; `secrecy` stays available to callers | technical-spec.md 3.3; default |
