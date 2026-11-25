# Unifs: Project Specification & Architecture Blueprint (v2.2)

Nov 25, 2026 · @bagi

Unifs combines several personal cloud storage accounts into one virtual drive, with a private, always-encrypted metadata layer and optional per-file content encryption.

**Version** 2.2
**Status:** architecture defined. The companion technical specification (v1.0) is complete and development can start.
**Type:** distributed cloud storage with optional encryption. This document describes architecture and behavior only; technology choices (languages, frameworks, libraries, algorithms, provider SDKs) belong in the technical specification.

## 1. Project Overview

### 1.1. Introduction

Unifs lets users connect multiple personal cloud storage accounts and combine their available capacity into one unified virtual storage system. Instead of managing several accounts independently, the user works with a single virtual drive. Behind it, the application:

- Connects and manages multiple cloud storage accounts.
- Combines their free capacity.
- Stores each file whole in a single account whenever possible, and splits it across accounts only when no single account can hold it.
- Optionally encrypts file contents locally before upload.
- Maintains a virtual file tree independent of how files are physically stored.
- Maintains an always-encrypted Master Vault describing the entire storage system.
- Maintains a fast local database for everyday access.
- Synchronizes the vault incrementally and recovers the whole system on a new device.
- Verifies integrity and detects external modification.

The first supported provider is Google Drive. The architecture is provider-independent, so other providers can be added later.

### 1.2. Core Principles

1. **Unified storage:** many accounts behave like one large virtual drive.
2. **Virtual structure:** names, folders and moves exist only in the virtual file tree. File parts in the cloud have opaque random names, and vault objects carry only a structural name with a revision number.
3. **Always-private metadata:** the Master Vault is always encrypted. Providers never see filenames, folder structure, or file-to-account mappings.
4. **Optional content encryption:** users choose whether files are encrypted. Unencrypted files can be opened directly in the provider; encrypted files cannot.
5. **Password-protected key envelope:** the Vault Key and File Key live together in one envelope that is encrypted with the user's password. Changing the password re-encrypts only that envelope.
6. **Rotatable vault key, stable file key:** the Vault Key can be rotated manually because the vault is small. The File Key stays fixed in version 2.2, since rotating it would mean re-encrypting all stored data.
7. **Rebuildable local state:** the local database is a projection of the vault and can always be rebuilt.
8. **Recoverability:** the system can be restored on another device from the cloud-stored vault and envelope, using the password or one of five one-time recovery keys.
9. **No bypassing of provider rules:** the application respects each provider's quotas, terms and API policies.

### 1.3. Storage Capacity Consideration

Google personal accounts generally offer up to 15 GB of free storage shared across Drive, Gmail and Photos. The application must calculate the actual available capacity of each account instead of assuming the advertised quota, and must re-check it when placing data, since usage can change outside the application.

## 2. Product Objectives

- One interface for multiple cloud accounts.
- Maximize the combined usable capacity.
- Keep files whole whenever possible and split them only when necessary.
- Protect structure and metadata through an always-encrypted vault.
- Offer optional client-side file encryption.
- Make password changes cheap and recovery possible without the password.
- Avoid storing plaintext user data or metadata on application servers.
- Make storage management transparent to the user.
- Support safe account disconnection and removal.
- Support recovery after reinstallation or device loss.
- Detect corruption, interruption and external modification.
- Provide an extensible architecture for additional providers.

## 3. System Architecture

The application is divided into independent modules.

### 3.1. Account Manager

Connects and manages storage providers.

- Connect accounts through the provider's authorization flow.
- Support multiple accounts from the same provider.
- Display connected accounts with used and available capacity.
- Manage authorization and token refresh.
- Detect expired or revoked authorization.
- Disconnect accounts without deleting data.
- Remove accounts from the storage pool safely.
- Support adding new providers.

### 3.2. Encryption Engine

Handles all cryptographic operations.

- Generate the Vault Key and File Key.
- Derive an encryption key from the user's password and protect the Key Envelope with it.
- Create, read and update the Key Envelope (password change, Vault Key rotation).
- Generate the set of 5 recovery keys and create, find and delete their recovery copies.
- Encrypt and decrypt the Master Vault.
- Encrypt and decrypt file contents (for files in encrypted mode).
- Derive per-file keys.
- Verify authenticity and integrity.
- Manage the lifecycle of keys in memory (load, use, wipe).

All encryption happens locally before any data is uploaded.

### 3.3. Storage Engine

Handles physical storage operations.

- Choose where each file goes (placement).
- Split a file into parts only when necessary.
- Upload and download parts using streamed, resumable transport.
- Verify uploaded and downloaded data.
- Reassemble files from their parts.
- Retry interrupted operations.
- Detect missing or modified objects.
- Track free space and reservations.
- Perform migrations and optional consolidation.

### 3.4. Vault Manager

Manages the Master Vault.

- Create, unlock and decrypt the vault.
- Maintain account, file, part and configuration records.
- Maintain the transaction state needed for recovery.
- Create new revisions, snapshots and change records.
- Write a fresh snapshot under the new key during Vault Key rotation and remove the objects encrypted under the old key.
- Validate vault integrity.

### 3.5. Local Database Manager

Manages the local filesystem database.

- Keep the database consistent with the vault.
- Provide fast tree, metadata, search and part-mapping queries.
- Maintain the transaction journal and synchronization state.
- Rebuild the database from the vault when needed.

### 3.6. Synchronization Engine

Keeps the local database, the local vault copy and the cloud vault copy consistent.

- Detect local and remote changes, including a new envelope revision.
- Upload and download incremental changes.
- Detect and resolve revision conflicts.
- Manage snapshots and compaction.
- Recover interrupted synchronization.
- Support multiple devices.

### 3.7. Virtual Filesystem

Provides the unified view of all files.

- Browse files and folders.
- Upload and download.
- Rename and move (virtual operations), and delete (permanent in the first release: the file leaves the tree and its cloud objects are deleted; there is no recycle bin).
- Show storage usage and distribution.
- Show per-file protection state and integrity state.
- Provide thumbnails and previews.
- Provide virtual-drive integration in future versions.

### 3.8. Thumbnail and Metadata Service

- Extract metadata (MIME type, size, media properties such as dimensions and duration).
- Generate low-resolution thumbnails for images and videos.
- Store thumbnails in the vault, and keep a copy in the local cache directory.
- Restore thumbnails from the vault after a database rebuild, without downloading the original files.

## 4. Keys and the Key Envelope

Two random keys protect everything. They live together in one password-encrypted envelope, and five one-time recovery copies of that envelope provide a second way in.

### 4.1. Keys

Two independent random keys are generated once, when the vault is created:

- **Vault Key:** encrypts the Master Vault. Always used. It can be rotated manually (section 4.8) because the vault holds only metadata and is small.
- **File Key:** root key from which per-file keys are derived. Used only for files in encrypted mode. It never changes in version 2.2, because changing it would require downloading, decrypting, re-encrypting and re-uploading all stored data.

Each key carries a version identifier. Per-file keys are derived from the File Key, the file ID and the file's **key version**. In version 2.2 every file uses key version 1; the field exists so that lazy, per-file File Key rotation can be added later without changing the design (section 23).

### 4.2. The Key Envelope

The envelope is a small standalone object stored **alongside** the Master Vault, never inside it. Each revision is stored as its own object, and only the latest revision is kept. It has two parts:

- **Plaintext, authenticated header:** envelope format version, **revision number**, password-derivation parameters and salt. A new device needs these before it can derive anything, so they are readable without any key. They are authenticated, so tampering is detected. Rolling back to an older but genuine envelope revision is not detected in this release (section 22).
- **Encrypted body:** the Vault Key and the File Key (with their versions), encrypted with a key derived from the user's password.

Nobody can obtain the keys without the user's password.

### 4.3. Local Key Storage and Access

- After the first unlock on a device, the **unwrapped keys** are stored in the operating system's credential store. The password itself is never stored.
- The user enters the password only: on a new device, after the credential store is lost or cleared, when changing the password, after a Vault Key rotation done on another device, and when explicitly viewing key material.
- For each operation, the application loads the keys from the credential store, uses them, and wipes them from memory afterwards. Keys do not remain resident between operations.
- An optional stricter mode may require the password at every launch.
- Keys are never stored in the local database or in plaintext configuration.
- OAuth tokens are stored in the credential store and never enter the vault.

### 4.4. Password Change

1. Download the envelope and decrypt its body with the old password.
2. Derive a new key from the new password with a fresh salt.
3. Re-encrypt the body, increment the envelope revision, and upload.

Only the main envelope changes: no vault re-encryption, no file re-encryption, and the recovery copies stay as they are, because they contain the keys and not the password. Other devices keep working because the keys did not change; they need the new password only if their credential store is lost.

Concurrent password changes from two devices are detected through the envelope revision. The later writer must re-read and retry, so the vault can never be left locked.

### 4.5. Recovery Keys and Recovery Copies

- Setup generates **5 independent recovery keys**. They are random, long, shown to the user once, and stored by the user separately.
- For each recovery key there is one **recovery copy**: a standalone object holding the same envelope body (Vault Key and File Key), encrypted with a key derived from that recovery key. A recovery copy does not depend on the password.
- Each copy's cloud name is a **lookup ID** derived from its recovery key through a separate derivation. It is never the hash of the key itself, and it is unrelated to the key used for encryption. When the user enters a recovery key, the app computes the lookup ID and fetches exactly one object. If it does not exist, the key is invalid or already used.
- Recovery copies are immutable. They are created, and later deleted, only as a complete set.
- Copies are stored in a dedicated application-managed location next to the main envelope, and in the backup location when one is configured.

A recovery key can be used once. This is enforced by deleting its copy, not by cryptography (see section 22).

### 4.6. Using a Recovery Key

1. The user enters one recovery key. The app computes the lookup ID, downloads the copy and decrypts it to obtain the keys.
2. The user must set a new password. The app writes a new main envelope under it, with the revision incremented.
3. The app replaces the whole recovery set (section 4.7).

After this, the used key is invalid, and so are the other four old keys.

### 4.7. Replacing the Recovery Set

The set is replaced as a whole when:

- a recovery key has been used,
- the Vault Key has been changed (old copies would hold a stale key), or
- the user explicitly regenerates the recovery keys, which requires the password.

A password change alone does not replace the set.

Order of operations, which makes an interruption harmless:

1. Generate 5 new recovery keys and upload their 5 recovery copies, which contain the current keys.
2. Upload the new main envelope, if the operation changes it.
3. Show the new recovery keys to the user and require confirmation that they are saved.
4. Delete every old copy: all objects in the recovery location that are not part of the new set, in every location that holds copies.

Until step 4, the old copies still work, so a crash or an unsaved dialog cannot lock the user out. The journal records the new lookup IDs, so an interrupted replacement can be resumed or rolled back.

### 4.8. Vault Key Rotation (Advanced, Manual)

Rotation is started only by the user, from the advanced security settings. It re-encrypts the vault and leaves all stored files untouched.

1. Unlock the envelope with the password and generate a new Vault Key with a new version.
2. Upload an envelope that contains **both** the old and the new Vault Key (revision incremented).
3. Re-encrypt the vault: write a fresh snapshot under the new key, then remove the older snapshots, the change records and the backup vault copy, which are encrypted under the old key.
4. Upload an envelope that contains only the new Vault Key (revision incremented).
5. Replace the recovery set (section 4.7).
6. Other devices detect the new envelope revision and ask for the password once to obtain the new Vault Key.

At every step, the envelope holds a key that opens the vault as it currently stands, so a crash never locks the vault. The journal allows an interrupted rotation to resume. Rotation does not change the File Key, so an exposed File Key is not revoked by it.

### 4.9. Key Objects at a Glance

| Object | Stored in | Protected by | Changes when |
| --- | --- | --- | --- |
| Master Vault | Master account, optional backup | Vault Key | Every revision |
| Main Key Envelope | Master account, next to the vault | Key derived from the password | Password change, Vault Key rotation |
| Recovery copies (5) | Master account recovery location, optional backup | One recovery key each | A recovery key is used, Vault Key rotation, manual regeneration |
| Unwrapped keys | Operating system credential store | The operating system | First unlock on a device, key rotation |

## 5. Encryption Modes

### 5.1. Vault Encryption (always on)

The Master Vault is always encrypted. This is a property of the application, not a user setting. Because of this, a password is mandatory at vault creation, even if the user never enables file encryption.

### 5.2. File Encryption (optional, per file)

File encryption is a user setting that sets the **mode of newly uploaded files**:

- **Encrypted:** contents are encrypted locally before upload. Opening the cloud account directly shows unreadable data.
- **Unencrypted:** contents are uploaded as-is, so the user can open them directly in the provider.

Changing the setting affects new uploads only. Existing files keep the mode recorded in their metadata. Converting existing files is an explicit, optional migration (download, transform, re-upload) and never happens automatically.

Encrypted files are encrypted in independently authenticated segments, so large files can be processed as a stream and partial reads are possible.

The interface must show each file's protection state, since "encryption enabled" does not imply that older files are encrypted.

### 5.3. What "Readable in the Provider" Means

A file can be opened directly in the provider only if it is **unencrypted and not split**. A split file is stored as raw fragments and cannot be opened from the provider even when unencrypted. Because cloud objects have random names (see section 7), "readable" means the content can be opened, not that the file can be found there by its real name.

## 6. Master Vault

### 6.1. Role

The Master Vault is the authoritative, encrypted, portable source of truth. It contains everything needed to reconstruct the filesystem and storage configuration. Without it, the application would not know where any file's parts are stored.

### 6.2. Copies

1. **Local vault copy:** the working copy on the device.
2. **Master cloud vault:** the primary remote copy, stored in the user's chosen master cloud account, together with the main Key Envelope and the recovery copies.
3. **Optional backup vault:** an additional encrypted copy in another account or location, together with a copy of the envelope and of the recovery copies. These are replaced under the same rules as the master ones.

Copies may temporarily differ in revision during synchronization, but must represent the same logical state.

### 6.3. Contents

- **General:** vault ID, format version, current revision, Vault Key version, timestamps, compatibility information.
- **Accounts:** internal account ID, provider, display identifier, status, last known capacity, assigned role, provider-specific references. OAuth tokens are never stored here.
- **Filesystem:** the virtual folder tree and, for each file, all metadata required to rebuild the local database: virtual name, parent, MIME type, sizes, media metadata, timestamps, encryption mode, key version, integrity hashes, status, and a low-resolution thumbnail.
- **Parts:** for each file, the ordered list of parts with account, provider object ID, cloud object name, offset, length, integrity hashes and status.
- **Storage configuration:** placement settings, headroom, transport piece size, account priorities.
- **Transactions:** long-running structural operations in progress (migrations, deletions, Vault Key rotations, recovery-set replacements); last successful synchronization; recovery checkpoints. In-flight uploads are tracked in the local transaction journal, not in the vault.

The vault never contains the keys, the password, any recovery key, or any OAuth token.

### 6.4. Encryption

The vault is encrypted as a complete object with authenticated encryption, using the Vault Key. The Vault Key is itself obtained from the envelope (section 4). Its version is recorded in the vault header so that a device can tell which key a vault copy needs.

### 6.5. Versioning

Every completed logical change creates a new revision. Previous snapshots are preserved for recovery. A newer revision must never be silently replaced by an older one.

## 7. Files, Parts and Cloud Objects

### 7.1. File and Part Model

Every stored file is an **ordered list of parts**. An unsplit file is simply a file with one part. There is no special case for "whole" versus "chunked".

**File record:**

- Internal file ID.
- Virtual name, parent folder, creation and modification times.
- MIME type.
- Original size and stored size.
- Media metadata where applicable (for example dimensions, duration).
- Thumbnail (low resolution, stored in the vault) and its cache reference.
- Encryption mode and key version.
- Integrity hashes of the stored content: the provider checksum and the application hash.
- Part count.
- Status: pending, complete, deleting, or flagged.

**Part record:**

- Part index.
- Byte offset and length within the stored file.
- Storage account ID.
- Provider object ID.
- Cloud object name.
- Integrity hashes (provider checksum and application hash).
- Status: pending, verified, or missing.

Example: a file with two parts has part 1 stored in account X1 and part 2 in account Y4. Downloading retrieves both and joins them in order.

### 7.2. Virtual Tree and Cloud Naming

- Names, folders, renames and moves exist only in the virtual file tree. They never rename or move cloud objects.
- Each file part receives a **random opaque name** generated at upload, with no real name, extension or folder hierarchy.
- Cloud objects are stored flat inside an application-managed location in each account.
- The provider's own object ID is the primary pointer to the object. The random name is a stable application-level identifier used for recovery and for detecting orphaned objects (cloud objects that no vault record references).
- For unencrypted, unsplit files, the upload declares the real MIME type so the provider can preview the content. Other objects are uploaded as generic binary data.
- The main envelope and the recovery copies are separate objects with their own application-managed locations (section 4). They are not file parts and carry no file records. Vault objects (the envelope, snapshots and change records) are named by kind and revision number, so a new device can find the latest ones without any key. Recovery copies are named by their derived lookup ID.

## 8. Placement and Splitting

### 8.1. Rule

A file is split **only when no single connected account has enough free space to hold it**.

### 8.2. Algorithm

1. Compute the **stored size**, including any encryption overhead.
2. If one or more accounts can hold the whole file, choose by best fit: the account with the smallest free space that still fits. This preserves large free blocks for large files.
3. If none can, split the file. Fill the account with the most free space first, then the next, to minimize the number of parts.
4. If the total free space is insufficient, block the upload and inform the user.

### 8.3. Space Accounting

- Re-check provider quota immediately before placement.
- Reserve space for in-flight uploads so concurrent uploads cannot claim the same room.
- Keep a configurable headroom margin per account.
- Count the envelope, the recovery copies and the vault copies in the master account's usage.

### 8.4. Transport Piece Size

The configurable "chunk size" is the **transport piece size**: the size of pieces used for streamed, resumable uploads and downloads. It is unrelated to part size, which is decided by placement. Large files are always processed as a stream and never loaded fully into memory.

### 8.5. Consolidation

When space becomes available later, a background operation may merge split files into fewer parts. It is optional and follows the same transactional rules as any migration.

### 8.6. Trade-offs

Fewer parts means a file depends on fewer accounts, which improves reliability. Large parts make account removal harder, since migration may require a large free block elsewhere or a split.

### 8.7. Redundancy

The first version uses simple, verified placement without redundancy. Replication or erasure coding may be introduced later.

## 9. Upload and Download Workflows

### 9.1. Upload

1. Read the file locally as a stream and extract metadata (MIME type, size, media properties).
2. Generate a low-resolution thumbnail where applicable.
3. If the file is to be encrypted, derive the per-file key and encrypt as a stream.
4. Compute the stored size and run placement (section 8), reserving space.
5. Record the upload in the transaction journal.
6. Upload each part under a new random cloud object name.
7. Verify every uploaded part (provider checksum and application hash).
8. Write the file and part records, including the thumbnail, creating a new vault revision.
9. Synchronize the new revision to cloud storage.
10. Mark the transaction complete and the file status as complete.

A file is not considered safely uploaded until its parts are verified and its metadata is committed. After a crash, the journal is inspected and the upload is resumed or rolled back.

### 9.2. Download

1. Look up the file and its parts in the local database.
2. Check that the required accounts are accessible.
3. Download the parts (in order, streamed).
4. Verify each part's integrity.
5. Join the parts.
6. If the file is encrypted, derive its key and decrypt.
7. Deliver the original file to the user.

Encrypted-file authentication failures and hash mismatches are reported as corruption or tampering, and the file is flagged.

## 10. Local Database

### 10.1. Role

SQLite is the local filesystem database. It provides fast local access and holds:

- The virtual folder tree.
- File metadata.
- File-to-part mappings.
- Thumbnail references.
- Search indexes.
- Synchronization state.
- The transaction journal.

It does **not** hold encryption keys, recovery keys or OAuth tokens.

### 10.2. Principles

1. The Master Vault is the authoritative source of truth. The local database is a **rebuildable projection** of it.
2. The database may be deleted at any time and rebuilt from the vault.
3. Everything needed to rebuild the filesystem must exist in the vault.
4. All changes go through the transaction journal first. Neither the database nor the vault is written ad hoc, so they cannot drift apart.
5. The database is stored unencrypted. This is an accepted decision: it exposes only structure and metadata on the user's own device, never file contents or keys.

### 10.3. Thumbnail Cache

Thumbnails are stored as image files in a dedicated local cache directory, not inside the database. The database stores only references. The authoritative low-resolution thumbnails are stored in the vault, so the cache is disposable and is restored from the vault without downloading any file.

### 10.4. Local-only Data

Search indexes, the thumbnail cache and UI state are disposable. OAuth tokens are kept in the credential store and are re-established by reconnecting accounts.

## 11. Synchronization

### 11.1. Snapshots and Incremental Changes

- The vault is maintained as periodic **full snapshots** plus a **change log** of revisions applied since the last snapshot.
- Devices transfer only the changes they are missing, never the entire database.
- **Compaction** folds the change log into a new snapshot when it exceeds a configurable size or age. Earlier snapshots are retained under a retention policy.
- The envelope is a separate small object, so password changes are tiny uploads.
- A Vault Key rotation writes a fresh snapshot under the new key and removes the older snapshots and change records, which are encrypted under the old key (section 4.8).

### 11.2. Transactions

Operations involving multiple parts and metadata changes use the transaction journal: record the operation, perform it, verify it, commit the new revision, then mark it complete. After a crash, the journal is inspected and each incomplete operation is resumed or rolled back. Vault Key rotation and recovery-set replacement are journaled the same way.

### 11.3. Multiple Devices and Conflicts

- Revision numbers and optimistic concurrency apply to snapshots, change records and the envelope.
- Simultaneous modifications must never silently overwrite each other.
- Conflicting changes are reconciled automatically where safe, or presented to the user.
- A device that sees a newer envelope revision or a newer Vault Key version stops using its cached Vault Key and asks for the password once.
- A Vault Key rotation does not start while another device has uncommitted changes in progress, and other devices pause synchronization until the rotation has completed.

## 12. Account Management and Removal

### 12.1. Disconnect

- Remove or revoke local authorization.
- Preserve remote data and the account's vault records.
- Mark the account as disconnected; reconnection is possible later.
- Never delete anything automatically.

### 12.2. Remove from Storage Pool

1. Identify all parts stored in the account.
2. Find replacement accounts with enough space (splitting parts if needed).
3. Migrate the parts transactionally.
4. Verify the migrated data.
5. Update the vault and synchronize.
6. Delete the old objects only after verified migration.

If capacity is insufficient, the operation is blocked until the user adds storage.

### 12.3. Removing the Master Account

The master account holds the vault, the main envelope and the recovery copies. Removing it first moves all of these to a new master account: the vault snapshots and change log, the envelope, and the recovery copies. The recovery copies are moved as they are, since the app does not hold the recovery keys. The operation is journaled and verified before anything is deleted from the old account.

### 12.4. Delete Account Data

Permanent deletion is an explicit user operation that shows exactly what will be deleted. Expiring or revoked authorization never triggers deletion.

## 13. Recovery

### 13.1. New Device or Reinstallation, with the Password

1. Install the application and connect the account holding the master vault copy.
2. Download the main Key Envelope and read its header.
3. Enter the password and decrypt the envelope body to obtain the Vault Key and File Key.
4. Store the unwrapped keys in the credential store.
5. Download the latest vault snapshot and any newer change records.
6. Decrypt the vault and verify its integrity.
7. **Rebuild the local database:** folder tree, file metadata, part mappings and synchronization state.
8. Restore the thumbnails from the vault into the cache.
9. Reconcile pending transactions from the journal: resume or roll back incomplete uploads, migrations, deletions, rotations and recovery-set replacements.
10. Reconnect storage accounts through authorization (permissions are not restored by the vault).
11. Check that every stored part still exists, using provider metadata only (no content is downloaded), and flag any problems.

### 13.2. Recovery with a Recovery Key

Used when the password is lost. It follows the same steps as 13.1, with these differences:

1. Instead of the password, the user enters one of the 5 recovery keys. The app derives its lookup ID and downloads the matching recovery copy. If no copy exists, the key is invalid or has already been used.
2. The recovery copy is decrypted to obtain the keys.
3. The user sets a new password, which produces a new main envelope with the revision incremented.
4. The recovery set is replaced as described in section 4.7, and the user saves the new recovery keys.
5. Steps 4 to 11 of section 13.1 continue.

If both the password and every recovery key are lost, the vault and all encrypted files are permanently unrecoverable.

### 13.3. Missing or Inaccessible Accounts

- Identify all affected parts and files.
- Allow the user to reconnect the account.
- Report unrecoverable files clearly.
- Restore from replicas where redundancy exists (future).

### 13.4. Vault Corruption

If the latest vault revision is corrupt, fall back to the most recent valid snapshot and change records, and report any lost revisions.

## 14. Integrity and External Modification

### 14.1. Detection

Changes to stored objects are detected with two kinds of hashes. The provider's own checksum and modification information are used for routine checks, so these do not require downloading data. A stronger application hash is used for integrity verification and tamper detection, in particular on download. Both are recorded per file and per part.

Verification happens at two moments: when a file is uploaded, and when the user downloads or opens it. There are no scheduled integrity checks, so a file that was changed or deleted in the provider is noticed only when it is used.

### 14.2. Behavior

When a stored object is modified, replaced or deleted outside the application, the file is marked **flagged** and the user is notified. The application never silently overwrites, deletes or repairs a flagged file. For encrypted files, tampering or corruption also appears as an authentication failure when decrypting.

The same detection applies to the main envelope and the recovery copies: a missing or altered envelope is reported, and the user is prompted to restore it from the backup location or to regenerate the recovery set.

### 14.3. Known Limitation

Unencrypted files in a provider account can be edited, moved or deleted directly by the user. **Version 1 detects and reports such changes but does not define a resolution.** What the user or application should do with a flagged file (adopt the change, restore, discard) is deferred and documented as a known limitation.

## 15. Security Requirements

### 15.1. Cryptography

- Memory-hard password-based key derivation.
- Authenticated encryption for the vault, for the envelope body, for recovery copies and for encrypted file content.
- Cryptographically secure random generation for keys, recovery keys, nonces and object names.
- Recovery keys with enough randomness that they cannot be guessed or brute-forced.
- Separate derivations for each purpose: the recovery lookup ID, the encryption key of a recovery copy, and per-file keys never share a derivation.
- Independent nonces per encryption operation.
- Maintained, audited cryptographic libraries only; no custom primitives.

### 15.2. Privacy

- Plaintext file **contents** are never uploaded when a file is in encrypted mode.
- File names, folder structure, metadata, thumbnails, part mappings, account identifiers and configuration are always protected inside the encrypted vault.
- The main envelope body and the recovery copies are encrypted. Only the envelope header (format version, revision, derivation parameters, salt) is readable.
- Providers can see that there are 5 recovery copies, because they are separate objects, but not what is inside them or which key opens which.
- Unencrypted files expose their contents (and declared MIME type) to the provider by user choice. The product must make this clear.
- Providers can always observe object sizes, request timing and traffic patterns. The product must not promise otherwise.

### 15.3. Credential Security

- Unwrapped keys and OAuth tokens are stored only in the operating system's credential store.
- Keys exist in memory only while an operation uses them.
- The password and the recovery keys are never stored by the application.
- Never log: passwords, keys, recovery keys, tokens, or plaintext file contents.

### 15.4. Threat Model

Protects against:

- Providers inspecting metadata and encrypted file contents.
- Unauthorized access to cloud objects, including the envelope and the recovery copies, without the password or a recovery key.
- Corrupted or tampered parts, vault copies and envelope revisions.
- Interrupted uploads, interrupted rotations and application crashes.
- Unauthorized vault modification.

Does not protect against:

- A compromised device while keys are loaded or the credential store is accessible.
- Exposure of unencrypted files (by user choice).
- Local database contents (structure and metadata) being read on the user's own device.
- Anyone who holds an old copy of the envelope or of a recovery copy together with the matching password or recovery key (see section 22).
- Loss of the password together with all recovery keys.

## 16. Storage Provider Abstraction

The storage engine must not depend on any specific provider. Every provider implements a common interface:

- Authenticate and refresh authorization.
- Get account information and storage quota.
- Upload, download and delete objects (resumable, streamed).
- Find objects and check existence.
- List managed objects, including the contents of the recovery location.
- Report object checksum and modification information where available.

Google Drive is the first implementation. Later providers may include Dropbox, OneDrive and other compatible services.

## 17. User Interface

### 17.1. Dashboard

Total, used and available capacity; connected accounts; storage distribution; synchronization status; encryption status; recent activity; flagged files (found at upload or access time); recovery status (whether the 5 recovery copies exist).

### 17.2. Accounts

Provider, identifier, capacity, status, role, and disconnect/remove actions.

### 17.3. Files

File browser with folders, thumbnails, upload/download, rename, move, delete, progress, and per-file indicators for protection state (encrypted or not), split state and integrity state.

### 17.4. Settings and Security

- File encryption default for new uploads.
- Password change.
- Recovery keys: view the recovery status and regenerate the set of 5 (requires the password).
- Advanced: Vault Key rotation, with a clear warning that it creates a new recovery set and requires other devices to re-enter the password.
- Optional password-at-every-launch mode.
- Device and session information.
- Security status.

The recovery keys are shown once, with a mandatory confirmation that the user has saved them before the old ones are deleted.

### 17.5. Vault Management

Current revision, last synchronization, snapshots and backup status, recovery options, and export.

## 18. Functional Requirements (First Release)

- Multiple Google Drive account connections.
- Combined capacity calculation.
- Virtual file tree with virtual rename, move and delete.
- Whole-file placement with split-only-when-necessary.
- Optional per-file encryption and always-encrypted vault.
- Key Envelope holding the Vault Key and File Key, encrypted with the password; password change by re-encrypting the envelope.
- Set of 5 one-time recovery keys with recovery copies of the envelope; recovery and set replacement.
- Manual Vault Key rotation as an advanced action.
- Keys held in the operating system credential store.
- Local database with rebuild from the vault.
- Low-resolution thumbnails stored in the vault, thumbnail cache restored from it.
- Metadata extraction (name, MIME type, size, media properties).
- Integrity hashing (provider checksum and application hash) and verification.
- Detection and flagging of external modification.
- Transactional uploads with crash recovery.
- Incremental synchronization with snapshots and compaction.
- Account disconnection and safe removal.
- Device recovery.
- Storage dashboard.

## 19. Non-Functional Requirements

- **Secure:** sensitive operations happen locally; keys never reach providers.
- **Reliable:** interrupted operations, including key rotation and recovery-set replacement, are recoverable; no silent data loss and no state in which the vault is locked.
- **Scalable:** supports many files and multiple providers.
- **Efficient:** large files are streamed; synchronization is incremental; password change touches one small object.
- **Portable:** the system can be recovered on another supported device.
- **Maintainable:** each module has a clear responsibility.
- **Transparent:** users can see where files are stored, whether they are protected, and whether recovery keys exist.

## 20. Development Roadmap

1. **Phase 1, Foundation:** project structure, provider abstraction, Google account connections, quota retrieval, account manager.
2. **Phase 2, Keys and Encryption:** key generation, Key Envelope with password-encrypted body, set of 5 recovery keys and recovery copies, recovery-set replacement, credential store integration, password change, Vault Key rotation, streamed file encryption and decryption.
3. **Phase 3, Master Vault and Local Database:** vault format, encryption, revisions, thumbnails in the vault; local database; transaction journal; rebuild from vault.
4. **Phase 4, Storage Engine:** placement and splitting, streamed uploads and downloads, verification, reassembly, retries, space reservation.
5. **Phase 5, Virtual Filesystem and Metadata:** virtual tree, metadata extraction, thumbnails, search, integrity checks and flagging.
6. **Phase 6, Synchronization:** snapshots, change log, compaction, conflict detection, envelope revisions, crash recovery.
7. **Phase 7, Account Lifecycle and Recovery:** disconnect, reconnect, migration, safe removal (including the master account), device recovery with the password and with a recovery key, missing-account handling.
8. **Phase 8, User Interface:** dashboard, file browser, accounts, settings and security, recovery key display and confirmation, vault management, progress and error reporting.
9. **Phase 9, Reliability and Release:** security review, large-file tests, interrupted-upload tests, device-recovery tests (password and recovery key), interrupted key-rotation and recovery-set-replacement tests, concurrent-device tests, vault-corruption tests, release preparation.

## 21. Design Decisions

1. The Master Vault is the authoritative, encrypted, portable source of truth and is always encrypted.
2. The local database is a rebuildable, unencrypted projection of the vault and never holds keys.
3. The Key Envelope is stored alongside the vault, never inside it. Its header is plaintext and authenticated; its body is encrypted with a key derived from the password.
4. The Vault Key and the File Key live together in the envelope. The File Key never changes in version 2.2. The Vault Key can be rotated manually.
5. The password only decrypts the envelope. A password change re-encrypts the envelope and nothing else.
6. Unwrapped keys live in the operating system credential store and in memory only during use.
7. There are exactly 5 recovery keys. Each has its own recovery copy of the envelope body, named by a lookup ID derived from the key.
8. Recovery keys are one-time use. Using one, rotating the Vault Key or regenerating the keys replaces the whole set: new copies are uploaded and confirmed saved before any old copy is deleted.
9. A password change does not replace the recovery set.
10. File encryption is optional, per file, and applies to new uploads only.
11. Every file is a list of parts; unsplit files have one part.
12. Files are split only when no single account can hold them.
13. Cloud objects have random opaque names; the virtual tree owns all real names and structure.
14. Every part is verified with the provider checksum and an application hash; every migration and upload is transactional.
15. External modification is detected and flagged; resolution is deferred.
16. Account disconnection never deletes data; removal migrates or accounts for every affected part.
17. Revision conflicts are always detected, including envelope revisions.
18. Low-resolution thumbnails are stored in the vault so that restore needs no file downloads.
19. Provider integration stays independent of the storage engine.
20. The application never relies on bypassing provider quotas, restrictions or policies.

## 22. Known Limitations

- **A password change does not revoke exposed keys.** The keys inside the envelope never change on a password change. Anyone who holds an old copy of the envelope together with its old password, or a recovery copy together with its recovery key, obtains the File Key. That key still decrypts all encrypted files, including files uploaded later, as long as the attacker can read the stored data. The application keeps only the latest envelope revision, but cannot control provider-side history, trash or backups.
- **Only the Vault Key can be rotated in version 2.2.** Rotating it protects the vault going forward, but an exposed File Key stays valid. Old vault snapshots kept in provider history remain readable with the old Vault Key.
- **One-time use of recovery keys is enforced by deleting copies, not by cryptography.** A used or replaced recovery copy may persist in provider history or trash.
- If the password and all 5 recovery keys are lost, the vault and all encrypted files are permanently unrecoverable.
- The master account holds the vault, the envelope and the recovery copies. Losing it without a backup location loses all three.
- Externally modified or deleted files are detected and flagged but not automatically resolved.
- Unencrypted files expose contents to the provider; split files cannot be opened directly in the provider.
- Cloud objects cannot be identified by real name in the provider.
- Providers can observe object sizes, timing and traffic patterns, and can see that there are 5 recovery copies.
- A compromised unlocked device is out of scope.
- No redundancy in the first release; losing an account can lose the files stored in it.
- Files changed or deleted in the provider are noticed only when they are used, because there are no scheduled integrity checks.
- Rolling back to an older but genuine envelope revision is not detected.
- Access to existing cloud objects belongs to the application's OAuth client identity, so the client ID can never change.
- Snapshot size grows with the number of thumbnails, so very large libraries make snapshots and compaction heavy.
- Delete is permanent: there is no recycle bin in the first release.

## 23. Future Features

- **File Key versioning (lazy per-file key rotation):** the envelope body holds several File Key versions. New files use the newest version, and each file's recorded key version selects the key. A key that leaked through an old envelope then cannot decrypt files uploaded after the rotation. Old files stay readable and exposed until they are migrated. Every rotation replaces the recovery set, as with the Vault Key.
- Additional providers (Dropbox, OneDrive, WebDAV and others).
- Virtual drive mounting and file-manager integration.
- Redundancy, replication and erasure coding.
- Automatic storage balancing and consolidation.
- Resolution strategies for externally modified files.
- Selective synchronization.
- Encrypted sharing.
- Multiple vaults and team storage.
- Mobile applications.
- Storage health monitoring and automatic disaster recovery.

## 24. Resolved Decisions and Open Questions

### 24.1. Resolved

| Question | Decision |
| --- | --- |
| Thumbnails and restore | Low-resolution thumbnails are stored in the vault, so a restore needs no full downloads and the vault stays small. |
| Hashing | Both: the provider checksum for routine checks, a stronger application hash for integrity verification and tamper detection. |
| Where the keys live | Vault Key and File Key together in one envelope, encrypted with the password. |
| Vault Key | Can be rotated manually, as an advanced action. |
| Recovery | 5 one-time recovery keys, each with its own envelope copy named by a derived lookup ID. |
| Replacing recovery copies | All old copies are deleted when a recovery key is used or the Vault Key changes, after the new set is uploaded and confirmed saved. |
| File Key | Fixed in version 2.2; versioning is a future feature. |
| Backup location | Optional. Setup offers and recommends it. It is always a second account and mirrors the master after each commit without blocking it. |

### 24.2. Open

None.

Details such as the recovery key encoding, the derivation functions and their parameters, and the envelope format belong in the technical specification.

## 25. Product Vision

Unifs turns multiple independent cloud storage accounts into one unified, recoverable storage space. Users work with a single virtual drive, while Unifs handles placement, encryption, synchronization, recovery and integrity behind the scenes. The vault keeps structure private from providers, and users decide whether file contents are encrypted as well.

**Unifs: One unified storage space. Multiple cloud providers. Your keys. Your data.**
