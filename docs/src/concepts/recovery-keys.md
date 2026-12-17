# Recovery keys

## What it is

A recovery set is five independent recovery keys. Each key is a 35-byte payload written in a 69-character text form. For each key, Unifs uploads a recovery copy of the vault's key lists, sealed under a key derived from that recovery key. Any one of the five keys opens the same key lists and lets the user set a new password.

```mermaid
flowchart LR
    S["version byte + 32 secret bytes"] --> H["BLAKE3"]
    H --> C["first 2 bytes = checksum"]
    S --> P["35-byte payload"]
    C --> P
    P --> B["Crockford Base32<br/>56 symbols"]
    B --> T["69 characters<br/>dash every 4 symbols"]
```

## Why the project uses it

- A forgotten password would otherwise mean permanent loss. The provider stores ciphertext and never sees a key.
- Recovery copies are small. They contain the key lists, not the vault data, so they cost five tiny objects regardless of vault size.
- Five independent keys mean one lost or damaged copy does not lock the user out.
- The text form is typeable: uppercase Crockford Base32, fixed length, and a checksum that catches a single typo.
- Copies let the user recover without the old password while still requiring something the user holds.

```mermaid
flowchart TD
    A["forgotten password"] --> B["recovery key"]
    B --> C["its copy on the provider"]
    C --> D["same key list"]
    D --> E["set a new password"]
    F["five independent keys"] --> G["one lost copy is not a lockout"]
    H["fixed text form with checksum"] --> I["typeable, catches a typo"]
    J["something the user holds"] --> B
```

## How it works in Unifs

The diagram shows one recovery set from generation to deletion: five keys and five copies, the unlock path through a copy, the regeneration path, and the confirmation that deletes the previous copies.

```mermaid
flowchart TD
    SET["5 recovery keys"] --> LOOKUP["5 lookup ids<br/>derive_recovery_lookup"]
    LOOKUP --> COPIES["5 recovery copies<br/>UNFR, sealed EnvelopeKeys"]
    SET --> UNLOCK["UnlockWithRecoveryKey"]
    COPIES --> OPEN["open copy<br/>derive_recovery_copy_key"]
    UNLOCK --> OPEN
    OPEN --> CHECK["verify keys open a snapshot"]
    CHECK --> NEWENV["new Key Envelope<br/>revision + 1"]
    NEWENV --> NEWSET["new recovery set<br/>5 keys, 5 copies"]
    REGEN["RegenerateRecoveryKeys"] --> NEWSET
    NEWSET --> CONFIRM["ConfirmRecoveryKeysSaved<br/>delete previous copies"]
    CONFIRM --> DONE["used recovery key stops working"]
```

### The recovery key format

| Part | Size | Content |
| --- | --- | --- |
| Version | 1 byte | `1` |
| Secret | 32 bytes | Random bytes |
| Checksum | 2 bytes | First two bytes of BLAKE3 over the first 33 bytes |
| Payload | 35 bytes | Version, secret and checksum |

The payload is encoded as 56 symbols from the alphabet `0123456789ABCDEFGHJKMNPQRSTVWXYZ`. Each symbol carries 5 bits, so 56 symbols cover exactly 280 bits, or 35 bytes. `RecoveryKey::encode` inserts a dash after every four symbols: 56 symbols and 13 dashes give 69 characters.

`RecoveryKey::parse` is tolerant on input:

- case is ignored;
- dashes and ASCII whitespace are ignored;
- `O` maps to `0`, and `I` and `L` map to `1`.

It then rejects a wrong symbol count (`crypto.recovery.invalid_length`), a symbol outside the alphabet (`crypto.recovery.invalid_char`), an unknown payload version (`crypto.recovery.version`), or a checksum mismatch (`crypto.recovery.checksum`). The checksum comparison is constant time. The `UnlockWithRecoveryKey` command maps every parse failure to `app.recovery.invalid_key`.

### Lookup id and recovery copy

Each recovery key has two independent HKDF-SHA256 derivations:

| Derivation | Input | Output | Purpose |
| --- | --- | --- | --- |
| `derive_recovery_lookup` | 32-byte secret, no salt, label `unifs/recovery/lookup/v1` | 16-byte `LookupId` | Object name, published to the provider |
| `derive_recovery_copy_key` | 32-byte secret, 32-zero-byte salt, label `unifs/recovery/enc/v1` | 32-byte key | Seals and opens the recovery copy |

The object name is the lowercase hex of the lookup id: 32 characters. The name reveals no key material.

A recovery copy has this layout:

| Offset | Field | Size |
| --- | --- | --- |
| 0 | Magic `UNFR` | 4 |
| 4 | Format version, big-endian, value 1 | 2 |
| 6 | XChaCha20 nonce | 24 |
| 30 | XChaCha20-Poly1305 body and 16-byte tag | variable |

The body is the CBOR key list, the same `vault_keys` and `file_keys` structure used inside the Key Envelope, capped at 4096 bytes. A copy therefore contains every Vault Key version and the File Key, not only the current Vault Key.

### Uploading a set

At vault creation, `prepare_fresh_vault` generates five keys and, for each one, derives the lookup, seals a copy and uploads it to the Master account's recovery location. It then records the five lookup ids in the local database. Any upload failure deletes the objects already uploaded for this attempt and returns the error.

The same pattern runs after a Vault Key rotation, after a recovery-set regeneration, and during unlock with a recovery key. Each run writes five new copies under five new lookups.

### Opening a vault with a recovery key

1. Parse the text and derive the lookup id.
2. Search the recovery location for an object with that name. When the vault id is known, only the Master account is searched; otherwise every pending and connected account is searched in account-id order. Duplicate objects with the same name are all tried.
3. Download each candidate and open it with the copy key. A wrong key fails with `crypto.integrity.aead`; if no object carries the lookup name, the command fails with `app.recovery.copy_missing`; if copies exist but none opens, it fails with `app.recovery.invalid_key`.
4. Check that the recovered key list can decrypt at least one current snapshot. If it cannot, the copy is stale and the command fails with `app.recovery.copy_stale`.
5. Seal a new Key Envelope under the new password at the current envelope revision plus one, using the recovered keys.
6. Generate and upload a new recovery set, journal the new and previous lookup ids as a `recovery_set_replacement` operation, and return the new keys.
7. Rebuild the vault from the cloud, delete older envelopes, and report five copies present.

The new set is presented to the user for confirmation. The old copies stay on the provider until that confirmation.

### Confirmation and rollback

`ConfirmRecoveryKeysSaved` completes a pending `recovery_set_replacement` operation that is at `new_copies_uploaded`:

```mermaid
stateDiagram-v2
    [*] --> generated: regenerate or recovery unlock
    generated --> new_copies_uploaded: upload five copies
    new_copies_uploaded --> user_confirmed: ConfirmRecoveryKeysSaved
    user_confirmed --> old_copies_deleted
    old_copies_deleted --> done
    generated --> failed: rollback
    new_copies_uploaded --> failed: rollback
    done --> [*]
```

1. Check that every new lookup exists; otherwise fail with `app.recovery.copy_missing`.
2. Delete every previous copy.
3. Store the new lookup list, mark the journal `user_confirmed`, `old_copies_deleted`, then `done`.
4. Mark the recovery set acknowledged for this device and emit `RecoveryStatusChanged`.

`UnifsApp::rollback_recovery_replacement` is the other exit. It deletes the new copies and marks the journal failed, leaving the previous set usable as long as the journal has not reached `user_confirmed`; after that point the old copies are already gone. A failed upload during regeneration leaves the operation at `generated`; a later confirm returns `app.operation.not_found`, and the old keys still work.

### Status and acknowledgment

`GetRecoveryStatus` returns a `RecoveryStatusReport`:

| Field | Meaning |
| --- | --- |
| `copies_present` | Last computed count of recovery objects in the Master's recovery location whose names match the stored lookup list, or of all recovery objects when the list is empty |
| `copies_total` | Always 5 |
| `acknowledged` | Device-local flag in the `recovery_ack` table; a missing row means false |

Creation sets the flag to false before its first upload. Rotation sets it to false when it finishes, since the new set is presented to the user only then. Confirmation of a new set, and `AcknowledgeRecoveryKeys`, set it to true. The global `RecoveryStatusChanged` event carries only the two counts; the acknowledged flag comes from the query.

## Where it lives in the code

| Concern | Location |
| --- | --- |
| Payload, text encoding, checksum | [`crates/crypto/src/recovery.rs`](../crates/crypto.md) |
| Lookup and copy-key derivation | [`crates/crypto/src/key_schedule.rs`](../crates/crypto.md) |
| Recovery copy seal and open | [`crates/crypto/src/recovery_copy.rs`](../crates/crypto.md) |
| Replacement journal and crash decisions | [`crates/crypto/src/journal.rs`](../crates/crypto.md) |
| Create, regenerate, confirm, recovery unlock | [`crates/app/src/vault_recovery/`](../crates/app.md) |
| Initial five copies and local lookup list | [`crates/app/src/vault_create/`](../crates/app.md) |
| Unlock command and rebuild | [`crates/app/src/vault_flow.rs`](../crates/app.md) |
| Object listing and lookup | [`crates/app/src/objects.rs`](../crates/app.md) |
| Lookup list and acknowledgment table | [`crates/db/src/database/vault_meta.rs`](../crates/db.md) |
| Protocol command and result types | [`crates/protocol/src/secret.rs`](../crates/protocol.md), [`crates/protocol/src/dto.rs`](../crates/protocol.md) |
| Settings recovery dialog | [`crates/ui-nsh/src/components/settings/`](../crates/ui-nsh.md) |

Rustdoc: [`RecoveryKey`](../api/crypto/struct.RecoveryKey.html), [`derive_recovery_lookup`](../api/crypto/fn.derive_recovery_lookup.html), [`derive_recovery_copy_key`](../api/crypto/fn.derive_recovery_copy_key.html), [`seal_recovery_copy`](../api/crypto/fn.seal_recovery_copy.html), [`open_recovery_copy`](../api/crypto/fn.open_recovery_copy.html), [`recovery_checksum`](../api/crypto/fn.recovery_checksum.html), [`RecoveryKeySet`](../api/protocol/struct.RecoveryKeySet.html), [`RecoveryStatusReport`](../api/protocol/struct.RecoveryStatusReport.html), [`RecoveryReplacementJournal`](../api/crypto/struct.RecoveryReplacementJournal.html).

```mermaid
flowchart TD
    T["types"] --> C["crypto<br/>payload, lookup, copy, journal"]
    C --> A["app<br/>create, regenerate, confirm, unlock"]
    A --> D["db<br/>lookup list, acknowledgment"]
    A --> P["protocol<br/>commands and results"]
    P --> U["ui-nsh<br/>settings dialog"]
```

## Rules and invariants

- A set has exactly five recovery keys and five distinct lookup ids. `RecoveryReplacementJournal::start` rejects any other count or a duplicate with `crypto.journal.recovery_set_shape`.
- A recovery key always encodes 35 bytes as 56 symbols and 69 characters. The checksum covers the version byte and the 32 secret bytes.
- A copy opens only with the recovery key that produced its lookup id. A different key fails authentication.
- A copy carries the full key list, including key versions. Recovery therefore returns the same keys a password unlock would return.
- The recovered keys must decrypt at least one current snapshot before they are accepted.
- The stored lookup list decides which copies are current. `count_recovery` ignores objects outside the list once the list is non-empty.
- Recovery-set regeneration deletes old copies only after the user confirms the new set; until then both sets are valid. Password change leaves the copies unchanged. Vault Key rotation replaces the lookup list without a recovery journal and invalidates the old copies immediately.
- Recovery keys are never stored by the app. They exist in the command result, the dialog and the user's copy.
- Key text and secret bytes are redacted in `Debug`. `SecretString` carries its value through serde so the IPC client receives it, but never log the encoded envelope.
- The Master account's recovery location holds the copies. A recovery unlock searches other accounts only to find the Master's objects when the Master is not yet known.

```mermaid
flowchart TD
    A["UnlockWithRecoveryKey"] --> B{"text parses:<br/>56 symbols, version, checksum?"}
    B -- no --> X["app.recovery.invalid_key"]
    B -- yes --> C{"object with lookup id?"}
    C -- no --> Y["app.recovery.copy_missing"]
    C -- yes --> D{"copy opens?"}
    D -- no --> X
    D -- yes --> E{"decrypts a current snapshot?"}
    E -- no --> Z["app.recovery.copy_stale"]
    E -- yes --> F["seal new envelope<br/>and new recovery set"]
```

## Limitations and trade-offs

- One-time use is deletion-based, not cryptographic. Before confirmation the used copy is still on the provider, so the same key opens the vault again. After confirmation the lookup returns no object and the command fails with `app.recovery.copy_missing`.
- Deletion does not necessarily remove provider history, trash or versioned copies. A retained copy may still open the vault.
- There is no threshold scheme. Any one of the five keys opens all key lists. The five copies protect against losing keys, not against one key being found.
- All five copies live on the Master account. Losing that account outside the app loses the copies; the in-app Master move copies the recovery objects to the new master.
- The checksum is two bytes. It catches typing mistakes, not a deliberate forgery; the copy's AEAD provides tamper detection.
- Confirmation is a separate command. If the user never confirms a regenerated or recovered set, the old copies remain counted as stale but stay on the provider.
- `copies_present` is a count, not a health check. It does not download and test each copy.
- Five recovery keys are shown once. The app cannot show them again; a lost set requires regeneration while the vault is unlocked.

```mermaid
flowchart LR
    R["recovery set"] --> A["protects against"]
    R -.-> B["does not protect against"]
    A --> A1["forgotten password"]
    A --> A2["a lost or damaged copy"]
    B --> B1["one key being found"]
    B --> B2["provider trash or history"]
    B --> B3["loss of the Master account"]
    B --> B4["re-displaying the keys"]
```
