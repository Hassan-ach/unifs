# Glossary

Every project term, one or two lines each, with the page that explains it. Terms are ordered alphabetically. Where the code uses one word for two different things, both senses are listed with the qualifier the code uses.

```mermaid
flowchart LR
    G["Glossary"] --> K["Keys and crypto<br/>AEAD, HKDF, envelope, recovery"]
    G --> V["Vault and sync<br/>snapshot, change record, rebase"]
    G --> B["Bus and protocol<br/>command, query, DTO, error model"]
    G --> S["Storage and providers<br/>part, piece, placement"]
    G --> T["Testing and tooling<br/>testkit, fixture, golden test"]
    K --> PK["concepts/cryptography,<br/>master-vault, recovery-keys"]
    V --> PV["concepts/sync-protocol,<br/>vault-lifecycle"]
    B --> PB["concepts/ui-bus,<br/>error-model"]
    S --> PS["concepts/placement,<br/>provider-abstraction"]
    T --> PT["concepts/testing"]
```

| Term | Definition | Page |
| --- | --- | --- |
| Access token | Short-lived Google OAuth token used to call the Drive API. | [OAuth with PKCE](concepts/oauth-pkce.md) |
| Account | One connected storage provider account that holds file parts. | [Unified virtual drive](concepts/unified-drive.md) |
| Account role | `Master`, `Secondary` or `Backup`. Exactly one account per vault is Master. | [Unified virtual drive](concepts/unified-drive.md) |
| Account status | Connection state reported for an account: `Active` or `Disconnected`. | [Unified virtual drive](concepts/unified-drive.md) |
| AEAD | Authenticated encryption with associated data. Unifs uses XChaCha20-Poly1305. | [Cryptography](concepts/cryptography.md) |
| App config | Validated application settings parsed from `config.toml` by `support::AppConfig`. | [Configuration](concepts/configuration.md) |
| App hash | BLAKE3 over stored bytes, recorded per part and once per node. The node value covers the whole object. | [Integrity verification](concepts/integrity.md) |
| Applied log | The record of which change-record name was applied at each vault revision, and the contiguous applied-through revision. | [Sync protocol](concepts/sync-protocol.md) |
| Argon2id | Password-based key derivation used to turn the vault password into the envelope key. Parameters are bounded by configuration. | [Cryptography](concepts/cryptography.md) |
| Associated data | Data authenticated by the AEAD but not encrypted; here the container header. | [File encryption](concepts/file-encryption.md) |
| Backup account | The account that receives a best-effort mirror of the Master Vault's vault and recovery objects after a commit. | [Master Vault](concepts/master-vault.md) |
| Binding id | The 16-byte value in a container header that binds the encrypted object to its logical owner. | [File encryption](concepts/file-encryption.md) |
| Bootstrap vault id | Temporary credential namespace used by accounts connected before a vault exists; a rebind moves the credentials to the real vault id. | [Vault lifecycle](concepts/vault-lifecycle.md) |
| Bus | The channels connecting clients to `app` (in-process in tests, over IPC in production): one command channel, one query channel and one global event broadcast. | [UI and core message bus](concepts/ui-bus.md) |
| Cancel flag | `provider_api::CancelFlag`, the shared atomic that running flows and provider calls check. | [UI and core message bus](concepts/ui-bus.md) |
| Canonical CBOR | CBOR with map keys sorted at every level, so equal payloads encode to equal bytes. Vault snapshots and change records use it. | [Master Vault](concepts/master-vault.md) |
| Change record | One vault revision's ordered `VaultOp` list plus its base revision and device id, stored as an encrypted object. | [Master Vault](concepts/master-vault.md) |
| Change record header | The `types::ChangeRecordHeader` value inside a change-record payload: vault id, base revision, revision, device id and operations. | [Master Vault](concepts/master-vault.md) |
| Command | One of the 19 operations the UI can request from the core. | [UI and core message bus](concepts/ui-bus.md) |
| Command envelope | A `RequestId` paired with a `Command`; the unit submitted on the command channel. | [UI and core message bus](concepts/ui-bus.md) |
| Command kind | The payload-free tag of a `Command`, used by the operation registry. | [UI and core message bus](concepts/ui-bus.md) |
| Command replay | Re-submission of a request id that the core has already seen; the original outcome is replayed instead of executing again. | [UI and core message bus](concepts/ui-bus.md) |
| Commit sink | The `storage::CommitSink` port through which storage asks the caller to persist a `StorageChange`. | [Operation journals](concepts/operation-journals.md) |
| Compaction | Writing a snapshot at the live revision and deleting superseded change records and old snapshots. | [Master Vault](concepts/master-vault.md) |
| Config warning | A rejected configuration key or unreadable file, reported with its path and a stable error code; the default stays in effect. | [Configuration](concepts/configuration.md) |
| Consent timeout | Maximum time the loopback OAuth listener waits for the user to finish authorization. | [OAuth with PKCE](concepts/oauth-pkce.md) |
| Container | The encrypted framing of a file or vault object: header, segments and AEAD tags. | [File encryption](concepts/file-encryption.md) |
| Context token | A validated, non-secret token in an `ErrorContext` that names a field, account, node, vault or request. | [Error model](concepts/error-model.md) |
| Contract suite | `testkit::run_provider_contract`, the ordered checks every provider implementation must pass. | [Testing approach](concepts/testing.md) |
| Core handle | `protocol::CoreHandle`, the cloneable UI-side endpoint that submits commands and queries and receives global events. | [UI and core message bus](concepts/ui-bus.md) |
| Crash decision | The journal answer after a restart: roll back, roll forward, resume or nothing. | [Operation journals](concepts/operation-journals.md) |
| Credential blob | The versioned CBOR value the app stores for an account, containing the provider credential (the refresh token for Google Drive). | [OAuth with PKCE](concepts/oauth-pkce.md) |
| Deferred account | A pending account whose provider could not be restored at startup; it keeps its record but has no runtime provider. | [Vault lifecycle](concepts/vault-lifecycle.md) |
| Dev local provider | `provider-local`, the on-disk fake provider enabled by the `dev-local-provider` feature in debug builds. | [Testing approach](concepts/testing.md) |
| Device id | UUID of the device that authored a change record or started a pending operation. | [Master Vault](concepts/master-vault.md) |
| Dispatch | The `app` ingress loop and single command worker that route bus messages. | [UI and core message bus](concepts/ui-bus.md) |
| DTO | A shared data struct delivered over the bus, such as `NodeSummary` or `StorageStatsReport`. | [UI and core message bus](concepts/ui-bus.md) |
| Envelope head | The pair of envelope revision and key version used to compare envelopes during sync. | [Sync protocol](concepts/sync-protocol.md) |
| Envelope race | Two devices writing Key Envelopes at the same revision; resolved by revision and a deterministic tie-break. | [Sync protocol](concepts/sync-protocol.md) |
| Envelope revision | The write counter in a Key Envelope object name; the highest revision is the current envelope. | [Key hierarchy](concepts/key-hierarchy.md) |
| Error code | A stable dotted lowercase string (for example `app.vault.invalid_password`) that identifies an error across crates. | [Error model](concepts/error-model.md) |
| Error context | Optional non-secret fields attached to an `ErrorDto`: account, node, vault, request, field, retry delay or count. | [Error model](concepts/error-model.md) |
| Error kind | One of nine stable categories (`Transient`, `RateLimited`, `AuthExpired`, `QuotaExceeded`, `NotFound`, `Integrity`, `Conflict`, `UserActionRequired`, `Bug`) that drives handling and retry. | [Error model](concepts/error-model.md) |
| Error model | The error code, error kind and error context scheme shared across crates. | [Error model](concepts/error-model.md) |
| File encryption | The per-file choice between `Encrypted` and `Plain` storage, and the container that implements it. | [File encryption](concepts/file-encryption.md) |
| File Key | The key in the Key Envelope from which a per-file content key is derived with the file id. | [Key hierarchy](concepts/key-hierarchy.md) |
| Fixture | Pinned test input or expected output, such as the CBOR golden bytes or the error-kind table. | [Testing approach](concepts/testing.md) |
| Flag reason | The reason recorded when a downloaded file fails verification, reported by `FileFlagged`. | [Integrity verification](concepts/integrity.md) |
| Global event | A broadcast state change such as sync state, account status, a flagged file, recovery status or vault unlock. | [UI and core message bus](concepts/ui-bus.md) |
| Golden test | A test that compares encoded bytes against a committed fixture. | [Testing approach](concepts/testing.md) |
| Headroom | Bytes kept free on each account during placement, from `placement.headroom`. | [Placement and splitting](concepts/placement.md) |
| HKDF | HKDF-SHA256 with versioned purpose labels, used to derive the envelope key, recovery lookup, recovery copy key and per-file key. | [Cryptography](concepts/cryptography.md) |
| Idempotency key | A newtype over `RequestId` used to recognize a repeated submission. | [UI and core message bus](concepts/ui-bus.md) |
| Ingress loop | The `app::dispatch::serve` task that receives commands and queries from the bus. | [Runtime](runtime.md) |
| Integrity verification | Comparing provider checksum, app hash and size to detect corruption or substitution. | [Integrity verification](concepts/integrity.md) |
| Intent | The client-side tag stored next to a request id so a result can be routed back to the command that submitted it. | [ui-cli](crates/ui-cli.md) |
| Jitter | A random delay in `0..=backoff_bound` added to a retry. | [Transport, retries and quota](concepts/transport.md) |
| Journal | A durable state machine for an interrupted operation (upload, delete, relocation, password change, rotation, recovery replacement); download journals are in-memory only. | [Operation journals](concepts/operation-journals.md) |
| Key Envelope | The password-sealed object holding the versioned Vault Keys and File Keys. | [Key hierarchy](concepts/key-hierarchy.md) |
| Key hierarchy | The chain password -> envelope key -> Key Envelope -> Vault Key and File Key. | [Key hierarchy](concepts/key-hierarchy.md) |
| Key list | The versioned Vault Key list and the File Key list inside the Key Envelope. | [Key hierarchy](concepts/key-hierarchy.md) |
| Key schedule | The Argon2id and HKDF derivations that produce each key. | [Cryptography](concepts/cryptography.md) |
| Key version | The version number that selects a key from the Key Envelope and is recorded in a container header. | [Key hierarchy](concepts/key-hierarchy.md) |
| Late winner | A winning change record discovered for an already applied revision, which forces a rebuild instead of an incremental apply. | [Sync protocol](concepts/sync-protocol.md) |
| Local projection | The SQLite copy of vault metadata used to answer queries; it is a cache rebuilt from vault objects. | [Local projection](concepts/local-projection.md) |
| Local revision | The highest vault revision the SQLite projection has applied. | [Local projection](concepts/local-projection.md) |
| Location | A provider folder role: `Data`, `Vault` or `Recovery`. | [Provider abstraction](concepts/provider-abstraction.md) |
| Lookup id | The 16-byte HKDF-derived value that names a recovery copy, written as 32 lowercase hex digits. | [Recovery keys](concepts/recovery-keys.md) |
| Lookup list | The recovery lookup ids stored in the projection, used to find and prune recovery copies. | [Recovery keys](concepts/recovery-keys.md) |
| Managed folder | One of the Data, Vault or Recovery folders, or the configured root folder that contains them, created and verified by the provider. | [Provider abstraction](concepts/provider-abstraction.md) |
| Manual clock | A `support::Clock` implementation whose value moves only when a test sets or steps it. | [Testing approach](concepts/testing.md) |
| Marker | A SQLite control row such as the rotation marker or the bootstrap vault id. | [Local projection](concepts/local-projection.md) |
| Master account | The account whose `Unifs/Vault` and `Unifs/Recovery` folders hold the authoritative vault objects. | [Unified virtual drive](concepts/unified-drive.md) |
| Master move | Copying the vault to another account and swapping the Master role. | [Vault lifecycle](concepts/vault-lifecycle.md) |
| Master Vault | The set of vault objects in the Master account: Key Envelope, snapshots, change records and recovery copies. | [Master Vault](concepts/master-vault.md) |
| Migration | Moving a leaving account's file parts to the remaining accounts before removal. | [Vault lifecycle](concepts/vault-lifecycle.md) |
| Mirror | A provider-name level copy of the Master Vault's objects to the Backup account. | [Master Vault](concepts/master-vault.md) |
| NFC | Unicode Normalization Form C. Stored names and identifiers must already be NFC; the crate validates rather than silently normalizes. | [types](crates/types.md) |
| Nonce | The per-segment XChaCha20 nonce built from the header prefix, segment index and last flag. | [File encryption](concepts/file-encryption.md) |
| OAuth | The authorization-code flow with PKCE used to connect Google Drive. | [OAuth with PKCE](concepts/oauth-pkce.md) |
| One-time use | The rule that a recovery key stops working after one successful unlock because its copies are deleted. | [Recovery keys](concepts/recovery-keys.md) |
| Operation | A submitted command tracked by the operation registry, keyed by request id, with a cancel flag and a terminal event. | [UI and core message bus](concepts/ui-bus.md) |
| Orphan | A provider object that no vault record references; an orphan scan reports candidates older than the safety window. | [Sync protocol](concepts/sync-protocol.md) |
| Part | One provider object holding a contiguous slice of a file's stored bytes. | [Placement and splitting](concepts/placement.md) |
| Password change | Re-sealing the Key Envelope under a new password without changing the Vault Key. | [Vault Key rotation and password change](concepts/vault-key-rotation.md) |
| Piece | A chunk of a part sent in one provider call, sized by `transport.piece_size` and the provider's alignment. | [Transport, retries and quota](concepts/transport.md) |
| Piece size | Plaintext bytes per upload piece, from `transport.piece_size`. | [Transport, retries and quota](concepts/transport.md) |
| PKCE | Proof Key for Code Exchange: a per-session verifier and its SHA-256 challenge. | [OAuth with PKCE](concepts/oauth-pkce.md) |
| Placement | The pure decision of which account holds which part. | [Placement and splitting](concepts/placement.md) |
| Poll | One sync pass that lists heads, decides what to apply, and returns the next poll time. | [Sync protocol](concepts/sync-protocol.md) |
| Port | A trait through which production code receives time, randomness, I/O, credentials, a browser, dialogs or frame decoding. | [Ports and injection](concepts/ports-and-injection.md) |
| Projection | See local projection. | [Local projection](concepts/local-projection.md) |
| Provider | An implementation of `StorageProvider` and `ProviderFactory`; Google Drive is the only production provider. | [Provider abstraction](concepts/provider-abstraction.md) |
| Provider abstraction | The `StorageProvider` and `ProviderFactory` boundary that hides provider details. | [Provider abstraction](concepts/provider-abstraction.md) |
| Provider checksum | The provider's own hash of an object (MD5 for the Google Drive path), checked after transfer. | [Integrity verification](concepts/integrity.md) |
| Provider object id | The provider-native identifier of an object, at most 256 bytes. | [Provider abstraction](concepts/provider-abstraction.md) |
| Query | One of the 12 read requests a client can send. | [UI and core message bus](concepts/ui-bus.md) |
| Quota state | The provider's reported capacity and usage: `Finite`, `Unlimited` or `Unknown`, used for placement headroom. | [Provider abstraction](concepts/provider-abstraction.md) |
| Range read | Decryption of only the container segments that cover a requested plaintext range. | [File encryption](concepts/file-encryption.md) |
| Rate-limit escalation | The Google Drive rule that turns repeated rate-limited uploads into a daily-limit error with a fixed retry delay. | [Transport, retries and quota](concepts/transport.md) |
| Rebase | Replaying local `VaultOp`s written against the previous revision on top of the winning record. | [Sync protocol](concepts/sync-protocol.md) |
| Rebase conflict | A local operation that cannot be replayed on the winner, reported with its operation index and reason. | [Sync protocol](concepts/sync-protocol.md) |
| Rebind | Moving an account's credential from the bootstrap slot to a vault-scoped slot, with rollback and finalization phases. | [Vault lifecycle](concepts/vault-lifecycle.md) |
| Rebuild | Reconstructing vault state and the local projection from the newest decryptable snapshot plus contiguous change records. | [Vault lifecycle](concepts/vault-lifecycle.md) |
| Recovery copy | The key lists sealed under one recovery key, stored as a recovery-location object named by its lookup id. | [Recovery keys](concepts/recovery-keys.md) |
| Recovery key | A high-entropy key, shown as 69 characters, that opens one recovery copy and allows unlock without the password. | [Recovery keys](concepts/recovery-keys.md) |
| Recovery set | The five recovery keys and their five recovery copies, confirmed or regenerated as a group. | [Recovery keys](concepts/recovery-keys.md) |
| Redirect path | The local HTTP path the loopback listener accepts, for example `/oauth/callback`. | [OAuth with PKCE](concepts/oauth-pkce.md) |
| Request event | One item of a command's stream: `Accepted`, `Progress`, `Completed` or `Failed`. | [UI and core message bus](concepts/ui-bus.md) |
| Request id | The UUID that identifies a submission and correlates its events, operation and replay. | [UI and core message bus](concepts/ui-bus.md) |
| Reservation | A per-transaction, per-account byte hold written before an upload and released after the vault commit. | [Placement and splitting](concepts/placement.md) |
| Resumable session | A provider upload session that can continue from a confirmed offset after an interruption. | [Transport, retries and quota](concepts/transport.md) |
| Retry policy | `max_retries`, `backoff_base` and `backoff_cap` from the app config, used to decide retries. | [Transport, retries and quota](concepts/transport.md) |
| Retry-after | A provider-supplied delay before the next attempt, distinct from the locally computed backoff. | [Transport, retries and quota](concepts/transport.md) |
| Root node | The single folder with no parent; rename, move and delete reject it. | [vfs](crates/vfs.md) |
| Rotation phase | `Idle`, `OpenBySelf` or `OpenByOther`, derived from an open rotation and the device that started it. | [Vault Key rotation and password change](concepts/vault-key-rotation.md) |
| Runtime profile | The compile-time choice between the cloud profile and the local development profile, which selects separate config and data directories. | [Configuration](concepts/configuration.md) |
| Segment | One AEAD-protected chunk of a container, with a nonce built from the header prefix and the segment index. | [File encryption](concepts/file-encryption.md) |
| Segment size | Plaintext bytes per full container segment, from `container.segment_size`. | [File encryption](concepts/file-encryption.md) |
| Snapshot | A full encrypted vault state at one revision, stored as `snapshot-<20-digit revision>`. | [Master Vault](concepts/master-vault.md) |
| Split | Allocating one object's bytes across several accounts because no single account fits. | [Placement and splitting](concepts/placement.md) |
| State | The OAuth anti-forgery value returned in the callback and compared with constant-time equality. | [OAuth with PKCE](concepts/oauth-pkce.md) |
| Storage config | Persisted vault settings (`vault_format_version`, `encryption_default`, `container_segment_size_bytes`), distinct from app config. | [Master Vault](concepts/master-vault.md) |
| Stored size | The byte count the provider holds: equal to plaintext for a plain file, larger for an encrypted container. | [Placement and splitting](concepts/placement.md) |
| Sync protocol | The poll, winner, rebase and rebuild rules that make devices converge. | [Sync protocol](concepts/sync-protocol.md) |
| Terminal event | `Completed(CommandResult)` or `Failed(ErrorDto)`; the last event of a request stream. | [UI and core message bus](concepts/ui-bus.md) |
| Test kit | `testkit`, the dev-only provider contract suite, fixtures, clock and RNG helpers. | [Testing approach](concepts/testing.md) |
| Token exchange | The OAuth step that trades an authorization code for tokens. | [OAuth with PKCE](concepts/oauth-pkce.md) |
| Transport | Upload and download piece transport, concurrency, retries and quota handling. | [Transport, retries and quota](concepts/transport.md) |
| Unified virtual drive | One file tree over several provider accounts, with the vault as the only metadata source. | [Unified virtual drive](concepts/unified-drive.md) |
| Upload token | The versioned CBOR value that carries a resumable upload session URI and total size. | [Transport, retries and quota](concepts/transport.md) |
| Vault | One logical encrypted drive, described by a snapshot and its revision history. | [Master Vault](concepts/master-vault.md) |
| Vault format version | The persisted format version of the vault; the only valid value is `1`. | [Data layout](data-layout.md) |
| Vault id | The random 16-byte identifier of one vault. | [Master Vault](concepts/master-vault.md) |
| Vault Key | The key that encrypts vault snapshots and change records; it is carried in the Key Envelope and can be rotated. | [Key hierarchy](concepts/key-hierarchy.md) |
| Vault Key rotation | Generating a new Vault Key version, re-sealing the envelope and rewriting vault objects under the new version. | [Vault Key rotation and password change](concepts/vault-key-rotation.md) |
| Vault lifecycle | Create, unlock, rebuild, rebind, migrate, move the Master role and remove accounts. | [Vault lifecycle](concepts/vault-lifecycle.md) |
| Vault revision | The position in the snapshot-and-record sequence; the creation snapshot is revision 0. | [Master Vault](concepts/master-vault.md) |
| VaultOp | One typed mutation applied to a snapshot or projected to SQLite. | [Master Vault](concepts/master-vault.md) |
| Winner | The change record selected at a revision by earliest creation time, then smallest suffix, then object id. | [Sync protocol](concepts/sync-protocol.md) |
| Worker thread | The single `app` thread that executes one command at a time. | [Runtime](runtime.md) |
| XChaCha20-Poly1305 | The AEAD used for the envelope, the recovery copy and every container segment. | [Cryptography](concepts/cryptography.md) |
| zstd | The compression applied to vault payloads before encryption. | [Master Vault](concepts/master-vault.md) |
