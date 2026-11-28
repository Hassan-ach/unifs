# unifs-sync

Crate specification for the append-only vault commit protocol, envelope revision races, winner selection, rebase and conflict detection, polling decisions, rebuild triggers, the rotation guard, and orphan-scan planning. Companion to technical-spec.md sections 3.1, 3.2, 3.3, 4.1, 4.3, 4.4, 8.2 through 8.4, 9, 10.1, 11, 12.4 and 14, and blueprint.md sections 3.6, 4.4, 4.8, 11.1 through 11.3, 13.4 and 14.

---

## 1. Purpose and boundaries

### 1.1 What this crate does

- Defines the deterministic same-revision winner rule of technical-spec.md 11.1: earliest provider creation time, then the lexicographically smaller random suffix.
- Resolves a change-record race into a won record or a lost record with the exact delete and retry effects the caller must perform. The loser deletes only its own losing object.
- Defines envelope revision selection of technical-spec.md 11.3 and 12.4: highest revision, earliest provider creation time when revisions are equal, then a deterministic identity tie-break.
- Verifies a commit against the envelope after upload and returns the re-encrypt-and-re-upload decision when the Vault Key version changed.
- Plans rebase of the caller's losing operations on top of the winning record and the state that follows it, applying the rebase table of technical-spec.md 11.2 and the numeric-name suffix rule of technical-spec.md 16 item 8.
- Plans polling outcomes of technical-spec.md 11.4: apply contiguous winners, pause for another device's rotation, resume after a finished rotation with one password request, and rebuild the projection when a late listing reveals an earlier winner for an already applied revision.
- Enforces the rotation guard of technical-spec.md 11.4 and 16 item 12, including the local uncommitted-change half of blueprint.md 11.3.
- Plans the orphan scan of technical-spec.md 11.5 as a report-only list of unreferenced objects older than the configured safety window.
- Supplies the thin orchestration types the composing crate needs: a projection port, a provider upload port, and a change-record preparation step that consumes an injected clock and RNG.
- Maps every own failure to the stable error model of technical-spec.md 4.3 and passes vault, types, support and provider errors through with their original code and kind.

### 1.2 What this crate must never do

- Perform network, filesystem, database, credential-store, browser, OS-clock or OS-CSPRNG access directly. Provider operations are reached through `unifs-provider-api` traits; time and randomness arrive as `Clock` and `Rng` (technical-spec.md 4.1; AGENTS.md).
- Own the provider transport pipeline, upload journal, reservations, retry timing or placement. Those belong to `unifs-storage` (technical-spec.md 10; specs/unifs-storage.md).
- Encode, decode or seal vault objects. Object names, snapshot and change-record payloads, container cryptography, compaction plans, pending summaries and rotation-guard primitives belong to `unifs-vault` (technical-spec.md 8; specs/unifs-vault.md).
- Own the SQLite projection, its journal guard or its schema. The composing crate supplies the projection adapter behind the port of section 4.8 (technical-spec.md 3.2 rule 4, 9).
- Define vault domain records or the `VaultOp` set. Those belong to `unifs-types` (specs/unifs-types.md 5).
- Hold, derive, log or return passwords, keys, recovery keys, tokens, credential blobs, file contents or provider response text (technical-spec.md 4.4; blueprint.md 15.3).
- Delete another device's winning object, delete any object automatically, or overwrite a conflicting change silently. The orphan scan reports only, and a conflicting rebase never returns committable operations.
- Use `unsafe`, or `unwrap`, `expect` or `panic` outside tests (AGENTS.md; technical-spec.md 4.1).
- Change a stable code, kind, tie-break, suffix form or fixture expectation without a specification change.

---

## 2. Place in the workspace

### 2.1 Dependencies

| Direction | Crate | What crosses the boundary |
| --- | --- | --- |
| Depends on (workspace) | `unifs-types` | `VaultOp`, `ChangeRecordHeader`, `VaultRevision`, `EnvelopeRevision`, `KeyVersion`, `DeviceId`, node and account identifiers, `VaultId`, `Timestamp`, `ErrorKind` |
| Depends on (workspace) | `unifs-support` | `Clock`, `Rng`, `ErrorKindOf` |
| Depends on (workspace) | `unifs-provider-api` | `StorageProvider`, `ObjectInfo`, `ObjectName`, `MimeType`, `ProviderTimestamp`, `ProviderObjectId`, `CancelFlag`, `ProviderFuture` |
| Depends on (workspace) | `unifs-vault` | `ChangeRecordName`, `EnvelopeObjectName`, `VaultState`, replay and rotation-guard results, vault error pass-through |
| Depended on by | `unifs-app` | Commit orchestration, polling loop, rotation gating, orphan report, projection adapter wiring |
| Dev-dependencies | `unifs-provider-mock`, `unifs-testkit` | Deterministic provider integration and single-poll future driving |
| Must not depend on | any `unifs-provider-*` outside dev-dependencies, any `unifs-ui-*`, `unifs-db`, `unifs-storage`, `unifs-testkit` outside dev-dependencies | technical-spec.md 3.2 |

### 2.2 Parent document sections

| Section | Role in this spec |
| --- | --- |
| technical-spec.md 3.1, 3.2 | Responsibility row, ports and adapters, dependency rules |
| technical-spec.md 3.3 | Approved external crates |
| technical-spec.md 4.1 | Injected time and randomness; pure decision logic; no panicking |
| technical-spec.md 4.3, 4.4 | Stable error kinds; logging and redaction bans |
| technical-spec.md 8.2 through 8.4 | Change-record identity, replay input, compaction interaction |
| technical-spec.md 9 | Projection is disposable and rebuildable |
| technical-spec.md 10.1 | Placement is not a sync concern |
| technical-spec.md 11.1 through 11.5 | Commit protocol, rebase, envelope, polling, rotation guard, orphan scan |
| technical-spec.md 12.4 | Envelope selection during recovery |
| technical-spec.md 14, 17 phase 6 | Test layers, coverage floor and build order |
| blueprint.md 3.6, 4.4, 4.8, 11.1 through 11.3, 13.4, 14 | Synchronization role, envelope safety, key rotation, snapshots, conflicts, corruption fallback, integrity stance |

Out of scope here: envelope sealing and key derivation (7.2, 7.3), exact container bytes (7.5), snapshot compaction (8.4), SQLite schema (9.1), transport pipelines (10), account migration (12.2), device-recovery orchestration (12.4).

---

## 3. Vocabulary

| Term | Meaning |
| --- | --- |
| Revision candidate | One listed change-record object together with its parsed structural name and provider metadata |
| Envelope candidate | One listed envelope object together with its parsed revision and provider metadata |
| Revision race | Two or more change records claiming the same vault revision |
| Winner | The candidate selected by earliest provider creation time, then the smaller random suffix |
| Loser | Every other candidate in a revision race; only the caller's own losing object is ever deleted |
| Rebase | Re-planning the caller's losing operations on top of the winning record and the state that follows it |
| Conflict | A rebase situation whose safe automatic outcome is undefined, so the user decides |
| Name suffix | The numeric form inserted before the extension, `name (2).ext`, `name (3).ext` and so on |
| Applied log | The caller's record of which winner was applied at each revision it has already applied |
| Late winner | A candidate that arrives later and wins a revision the caller already applied |
| Poll plan | Determined actions for one poll: apply, rebuild, pause, resume, or nothing |
| Rotation guard | The rule that a rotation starts only when no other device has a pending operation and the caller has no uncommitted change |
| Rotation observation | What the caller decoded about a rotation from the log and pending summaries: none, started by self, started by other, or finished |
| Orphan candidate | A listed `Data` object that no vault part references and whose provider creation age reaches the safety window |
| Safety window | `orphan.safety_window`, the minimum age before an unreferenced object may be reported |
| Projection port | The caller-supplied adapter that applies a winning record or rebuilds the local projection |
| Commit verification | Re-reading the envelope after upload and reacting to a Vault Key version change |
| Inject clock and RNG | The `Clock` and `Rng` traits through which this crate obtains time and random suffixes |

---

## 4. Public contract

All decision operations are pure. Only the projection port and provider upload port have side effects, and those side effects belong to their implementations. Errors are `sync::Error` mapped per section 7 unless a port returns a provider error unchanged.

### 4.1 Revision candidates and winner selection

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| Candidate from object | `ObjectInfo` | Revision candidate | Object name is valid UTF-8 and a change-record name | Name and object are paired; revision comes from the name | vault.name.unknown, vault.name.revision, vault.name.suffix, sync.name.change |
| Select winner | Candidate slice, revision | Optional winner | — | Considers only candidates with that revision; earliest provider creation time wins; equal creation times choose the smaller 4-byte suffix; equal suffixes choose the smaller provider object id in byte order | — |
| Resolve race | Local candidate, listed candidates | Won or Lost | Local candidate is part of the race listing | Won when the local object identity is the winner; Lost otherwise, naming the winner, the caller's own object to delete, and the retry revision | sync.revision.missing, sync.revision.overflow |

The winner comparison is total and deterministic. Provider creation time is the conflict clock of technical-spec.md 11.1, never the local clock. The random suffix tie-break compares the four raw suffix bytes, which is also their lowercase hexadecimal order. The provider object id is a final tie-break that no normal race reaches; it exists so two identical names with distinct objects still resolve deterministically.

A Lost resolution carries the winner's change-record name and provider object id, the caller's own losing provider object id to delete, and the next revision the caller must build on. The caller never deletes the winner.

### 4.2 Envelope selection and commit verification

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| Envelope candidate | `ObjectInfo` | Envelope candidate | Object name is a valid envelope name | Revision parsed from the name | vault.name.unknown, vault.name.revision, sync.name.envelope |
| Select envelope | Envelope candidates | Optional candidate | — | Highest revision wins; equal revisions choose the earliest provider creation time; equal times choose the smaller provider object id | — |
| Resolve envelope race | Local envelope candidate, listed candidates | Won or Lost | Local candidate is part of the race listing | Highest revision wins; Lost names the winner revision, winner object id, the caller's own object to delete, and the retry revision | sync.envelope.missing, sync.envelope.overflow |
| Verify commit | Published envelope head, re-read envelope head | Current or Reencrypt | Both heads carry revision and key version | Any key-version difference returns Reencrypt with the observed version; equal versions return Current regardless of revision | — |

Envelope selection is separate from change-log selection because an envelope revision is a separate sequence from a vault revision (specs/unifs-types.md 5.1). The highest revision is authoritative even when it was created after a lower one. A same-revision race uses the same earliest-creation rule as the change log, which technical-spec.md 11.3 requires.

Commit verification deliberately ignores a revision-only difference. A newer envelope with the same key version does not require re-encryption; a key-version change at any revision does, because a rotation finished between upload and verification. The caller re-encrypts the record under the current Vault Key and uploads it again under the same structural name.

### 4.3 Change-record preparation

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| Prepare change record | Post-apply vault state, device identifier, non-empty operations, `Clock`, `Rng` | Commit intent | Operations are non-empty | Revision is the state revision plus one; base revision is the state revision; creation time is the clock value; the change-record name is drawn from the RNG | sync.commit.empty, sync.revision.overflow, support and vault errors passed through |

The intent contains the owned `ChangeRecordHeader` and its `ChangeRecordName`. The caller encodes the header with `unifs-vault`, uploads it with the provider upload port, and then resolves the race. Preparation performs no I/O and reads time only through the supplied clock.

### 4.4 Rebase

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| Rebase | Local operations, winning record, state after the winner | Rebase plan | State already includes the winning record | No conflict: operations are the local operations with only the name and move adjustments of section 6.4. Any conflict: operations are empty and every conflict is listed | sync.rebase.name_too_long, sync.rebase.suffix_exhausted, vault and types errors passed through |
| Suffix one name | Name, ordinal of at least 2 | Suffixed name | Ordinal is at least 2 | Extension stays last; result has at most 255 Unicode scalars | sync.rebase.name_too_long, sync.rebase.suffix_exhausted |
| Next free name | Name, taken-name predicate | Suffixed name | Predicate is deterministic | Starts at ordinal 2 and returns the first candidate the predicate rejects as taken | same as suffix one name |
| Plan mergeable | Rebase plan | Boolean | — | True only when the conflict list is empty | — |

The rebase table is in section 6.3. A plan with a conflict is fail-closed: it carries no operations, so a caller cannot accidentally commit the unconflicted remainder and lose the user's conflicting change. The caller presents the conflicts and asks the user. A plan with no conflict may be committed after a new record is prepared on top of the winner.

### 4.5 Polling

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| Applied log | Applied-through revision, winner map | Applied log | No recorded revision exceeds the applied-through revision | Immutable; winner lookup by revision | sync.poll.inconsistent |
| Record applied | Applied log, revision, winner name | New applied log | Revision is the applied-through revision plus one or already recorded | Advances the applied-through revision or replaces a recorded winner | sync.poll.out_of_order |
| Plan poll | Poll state, candidates, rotation observation, current time, poll interval, newest snapshot revision | Poll plan | Poll interval is positive | Rebuild wins over apply when both are possible; actions are deterministic | sync.poll.inconsistent, sync.revision.overflow |

Polling returns one plan per poll. The decisions are in section 6.5. The plan never applies a gap: it applies the contiguous ascending run of winners above the applied-through revision and stops at the first missing revision. When no winner follows the applied-through revision and the supplied newest snapshot revision is greater than the applied-through revision, the plan returns only a rebuild action with a snapshot-ahead reason naming both revisions. A late winner for an already applied revision produces only a rebuild action. Rotation actions suppress apply actions for that poll.

### 4.6 Rotation guard

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| Rotation guard | Vault state, requesting device, local-uncommitted flag | Success | — | Blocks when the caller has an uncommitted change or when any pending operation was started by another device | sync.rotation.local_pending, sync.rotation.other_device_pending |
| Rotation phase | Vault state, requesting device | Idle, open by self, or open by other | — | Derived from the open rotation and the pending VaultKeyRotation summary | — |
| Pause required | Vault state, requesting device | Boolean | — | True exactly when a rotation is open and started by another device | — |

A pending operation started by the requesting device never blocks its own rotation, matching specs/unifs-vault.md 6.8. An open rotation makes other devices pause synchronization and then ask for the password once after the finish marker, as blueprint.md 11.3 requires.

### 4.7 Orphan scan

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| Plan orphan scan | Listed `Data` objects, referenced provider object ids, current time, safety window | Orphan plan | — | Candidates are unreferenced objects whose parsed creation age reaches the window; deferred objects are unreferenced but younger or without a parsed creation time; both lists sort deterministically | — |

The plan deletes nothing. It reports candidates so the user can decide. Object identity is the provider object id, which is the primary pointer (blueprint.md 7.2). A listed object whose id cannot be parsed as a valid provider object id cannot be referenced by a vault part, so it is treated as unreferenced.

### 4.8 Projection port

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| Apply record | Mutable projection adapter, winning `ChangeRecordHeader` | Success | Record is the next contiguous winner | Projection reflects the record; adapter persists its own applied log | sync.projection.apply |
| Rebuild | Mutable projection adapter | Success | — | Projection is rebuilt from the last valid snapshot and the current log | sync.projection.rebuild |

The trait has two methods and no data of its own. `unifs-app` implements it over `unifs-db`. The adapter owns the applied-winner bookkeeping and supplies the current applied log to the poll planner.

### 4.9 Provider upload port

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| Upload object | Provider, location id, object name, bytes, MIME type, cancel flag | `ObjectInfo` | Name and MIME type are valid for the provider | Begins an upload, sends one final piece when the byte length is positive, finishes, and returns the finished object information | provider errors unchanged |

The helper is the only place in this crate that touches `StorageProvider`. It sends the complete object as one final piece, which is legal for any object size in the provider contract because a final piece may be shorter than the alignment (specs/unifs-provider-api.md 6.1). Blocking, waiting and retrying remain outside.

---

## 5. Data and formats

This crate owns no binary format, no stored object and no database table.

| Value | Shape | Invariant |
| --- | --- | --- |
| Revision candidate | Change-record name plus provider object information | Name revision is the candidate revision |
| Envelope candidate | Envelope name plus provider object information | Name revision is the candidate revision |
| Winner selection | Candidate or none | Total order by creation, suffix and object id |
| Revision resolution | Won with name, or Lost with winner and effects | Lost always names the caller's own object to delete |
| Envelope resolution | Won with revision, or Lost with winner and effects | Lost never names another device's object for deletion |
| Commit intent | Change record plus change name | Revision is state revision plus one and base is the state revision |
| Rebase plan | Operations plus conflicts | Operations are empty when conflicts are non-empty |
| Rebase conflict | Operation index, reason, optional node and account identifiers | Index addresses the supplied local operation |
| Applied log | Applied-through revision plus revision-to-winner map | No map key exceeds the applied-through revision |
| Poll plan | Ordered actions plus next poll instant | Rebuild and rotation suppress apply actions |
| Rotation phase | Idle, open by self, open by other | Derived from vault state only |
| Orphan plan | Candidates plus deferred objects | Candidates are old enough and referenced by no part |
| Envelope head | Envelope revision plus Vault Key version | Values are the authenticated envelope values as read by the caller |

Additive enum variants and optional fields may be introduced without changing the meaning of existing values. A change to a comparison key, suffix form, fail-closed rule or error code is a specification change.

---

## 6. Behavior

### 6.1 Winner comparison

The comparison key, from most significant to least, is:

1. Provider creation time, compared with the `ProviderTimestamp` ordering of specs/unifs-types.md 4.3.
2. The four raw random-suffix bytes in byte order.
3. The provider object id as raw bytes in byte order.

The earliest key wins. Creation time comes from the provider listing, never from the local clock. A candidate whose name revision differs from the requested revision is not part of that race and is ignored by winner selection.

### 6.2 Race resolution

1. Select the winner among the candidates for the local candidate's revision.
2. When the winner's provider object id equals the local object id, the result is Won and the local name is kept.
3. Otherwise the result is Lost. It carries the winner name and object id, the local object id to delete, and the winner revision plus one.
4. A winner revision at the u64 maximum cannot be extended; resolution fails with a revision-overflow error instead of wrapping.

Envelope resolution follows the same steps over the envelope sequence. Its winner is the highest listed revision; within that revision the earliest creation time and then the smaller object id win. A loser retries at the winner revision plus one and deletes only its own losing envelope object.

### 6.3 Rebase table

| Situation | Result |
| --- | --- |
| Operations touch different nodes | Both are kept; the local operation list order is preserved |
| Both sides change the same node by any of create, update, rename, move, delete or thumbnail set | Conflict `SameNode` |
| Move into a folder the winning side deleted | Conflict `MoveIntoDeletedFolder` |
| Move or create under a parent that is absent for another reason | Conflict `MissingParent` |
| Move or create under a file | Conflict `ParentNotFolder` |
| Move would place a node under itself or a descendant | Conflict `Cycle` |
| Local operation targets a node the post-winner state lacks | Conflict `NodeMissing` |
| Local create uses an existing node identity | Conflict `NodeExists` |
| Local create has no parent and would add a second root | Conflict `Root` |
| Local parts set targets a folder or a missing node | Conflict `NotAFile` or `NodeMissing` |
| Local delete targets a missing node | Conflict `NodeMissing` |
| Local delete targets a folder that still has children | Conflict `FolderNotEmpty` |
| Both sides change the same account | Conflict `SameAccount` |
| Local account add uses an existing account identity | Conflict `AccountExists` |
| Local account update or removal targets an absent account | Conflict `AccountMissing` |
| Local account removal leaves parts referencing the account | Conflict `AccountInUse` |
| Both sides patch the same configuration field | Conflict `ConfigField` |
| Both sides touch the same pending-operation identity | Conflict `SamePending` |
| A pending-operation clear targets an identity the post-winner state lacks | Conflict `PendingMissing` |
| Local operation is a rotation marker | Conflict `Rotation` |
| A name is already taken in the target folder | No conflict; the later change receives a numeric suffix |
| The suffixed name would exceed 255 Unicode scalars | Conflict `NameTooLong` |
| The suffix ordinal is exhausted | Error, not a conflict |

Pending summaries are global by identity, so two devices setting different identities merge. A clear of an identity that the post-winner state no longer has is `PendingMissing`. Two writes to the same identity conflict as `SamePending`.

### 6.4 Rebase planning

1. Collect the node identities, account identities and configuration fields touched by the winning record.
2. Collect the node identities the winning record deleted.
3. Copy the post-winner node shape into a planning tree: identity, parent, kind and name.
4. Walk the local operations in order.
5. Reject a local operation that touches an identity the winner touched, with `SameNode` for nodes, `AccountMissing` policy for accounts and `ConfigField` for overlapping configuration fields.
6. Reject a local operation whose structural target is absent, of the wrong kind, cyclic, root-related or otherwise unsafe per section 6.3.
7. For a local create, rename or move, choose the requested name. When another node in the target folder already has it, choose the first free numeric suffix. A move that needs a rename emits a `NodeUpdated` name change immediately before the `NodeMoved`, so replay is valid in order.
8. Apply the adjusted operation to the planning tree and append it to the output.
9. When any conflict was found, return the conflict list and an empty operation list.
10. Otherwise return the adjusted operations in local order.

Name collisions are exact string comparisons and are case-sensitive. The planning tree includes every node in the post-winner state and every node created earlier in this rebase. A node's own current name does not collide with itself.

### 6.5 Numeric suffix form

- The extension is the last dot in the name plus everything after it, but only when that dot is neither the first nor the last character. Otherwise the whole name is the stem.
- The suffix is a space, an opening parenthesis, the decimal ordinal, a closing parenthesis, then the extension.
- The first ordinal is 2. Ordinal 1 is never produced.
- `report.txt` becomes `report (2).txt`, then `report (3).txt`, and so on.
- `archive.tar.gz` becomes `archive.tar (2).gz`.
- `.bashrc` becomes `.bashrc (2)`.
- `notes` becomes `notes (2)`.
- The result is NFC-valid because the stem and extension are copied from an NFC-valid input and the suffix is ASCII.

The free-name search stops at the first ordinal the taken predicate accepts as free. It never truncates the stem, and it fails with a conflict when the result would exceed the node-name bound.

### 6.6 Polling decisions

1. Compute the next poll instant as the supplied time plus the poll interval, saturating at the timestamp maximum.
2. When a rotation started by another device is observed and the state is not paused, return only PauseForRotation.
3. When a finished rotation is observed while paused, return only ResumeAfterRotation with one password request.
4. When a rotation started by the requesting device is observed, continue normally.
5. Group listed candidates by revision and select the winner for each group.
6. For every already applied revision that appears in the listing, compare the listed winner with the applied winner. The first difference in ascending revision order produces only a rebuild action with a late-winner reason naming the applied and arriving names.
7. Otherwise, collect the contiguous winners from the applied-through revision plus one. Stop at the first revision with no candidate.
8. When no winner was collected and the supplied newest snapshot revision is greater than the applied-through revision, return only a rebuild action with a snapshot-ahead reason naming both revisions.
9. Return one apply action per collected winner, in ascending revision order, followed by the next poll instant.
10. A late losing duplicate for an applied revision is harmless and produces no action.

The projection is disposable (technical-spec.md 9). Rebuilding is therefore always safe and is preferred over attempting to patch an applied revision.

### 6.7 Rotation behavior

- The rotation guard checks the local-uncommitted flag first, then the vault pending summary for any operation started by another device.
- Both failures are `Conflict`; the caller does not start a rotation and does not prompt the user.
- Rotation phase uses the open rotation value and the pending VaultKeyRotation summary. An open rotation with no matching pending summary is treated as owned by another device, which is the safe pause direction.
- A device that is not the starter pauses on the started marker and resumes after the finished marker, requesting the password once because the Vault Key version may have changed.

### 6.8 Orphan behavior

- Only `Data` objects are supplied to the planner; the caller lists that location.
- A referenced object is never a candidate, regardless of age.
- An unreferenced object with a parsed creation time is a candidate when the current time minus that creation time is at least the safety window.
- A creation time in the future or without a parsed value is deferred, not reported, because its age cannot be established.
- The safety window of zero makes every unreferenced object with a parsable creation time a candidate, including one created at the current instant.
- Candidates and deferred objects sort by creation time, then name bytes, then object id bytes.
- The plan has no delete effect. A user action is required to remove any candidate.

### 6.9 Concurrency and crash points

- Decision values are immutable. Candidate slices are not retained.
- The crate has no journal. A crash leaves the remote log, the envelope and the local projection untouched; the next poll or rebuild restarts from the last valid snapshot and log as blueprint.md 13.4 requires.
- The provider upload port has the crash behavior of the provider contract: an unfinished upload is invisible, and a finished object is a complete record.
- `Rng` access is exclusive for the duration of a call. No clock is read except through the supplied `Clock` in change-record preparation.

---

## 7. Errors

### 7.1 Error type

One `thiserror` value type, `sync::Error`, carries a stable code string and one of the nine kinds of technical-spec.md 4.3. `code()` returns the stable string, `stable_kind()` returns the kind, and `ErrorKindOf` is implemented. Errors carry no object bytes, key material, plaintext, provider text, display identifiers or file contents. Identifiers and revisions may appear only as validated values.

Errors originating in `unifs-vault`, `unifs-types` or `unifs-support` pass through with their original code and kind, so a caller sees the precise failing rule. Provider errors from the upload port are returned unchanged.

### 7.2 Catalog

| Code | Kind | Situation |
| --- | --- | --- |
| sync.name.change | Integrity | An object name cannot be parsed as a change-record name |
| sync.name.envelope | Integrity | An object name cannot be parsed as an envelope name |
| sync.revision.missing | Integrity | The local candidate is absent from the race listing |
| sync.revision.overflow | Integrity | The winner revision is the u64 maximum and cannot be extended |
| sync.envelope.missing | Integrity | The local envelope candidate is absent from the race listing |
| sync.envelope.overflow | Integrity | The winning envelope revision is the u64 maximum and cannot be extended |
| sync.commit.empty | Bug | Change-record preparation was called with no operations |
| sync.rebase.name_too_long | Integrity | A suffixed name would exceed the node-name scalar bound |
| sync.rebase.suffix_exhausted | Bug | The numeric suffix ordinal would overflow |
| sync.poll.inconsistent | Integrity | The applied log contains a revision above its applied-through value |
| sync.poll.out_of_order | Conflict | An applied-log update names a revision that is neither next nor already recorded |
| sync.rotation.local_pending | Conflict | A rotation was requested while the caller has an uncommitted change |
| sync.rotation.other_device_pending | Conflict | A rotation was requested while another device has a pending operation |
| sync.projection.apply | Transient | The projection adapter failed to apply a winning record |
| sync.projection.rebuild | Transient | The projection adapter failed to rebuild |

### 7.3 Bus boundary

This crate does not assemble the three-field bus envelope. `unifs-protocol` maps code and kind. Context passed upward contains only identifiers, revisions and numeric bounds.

---

## 8. Configuration

| Concern | Owner | Detail |
| --- | --- | --- |
| Poll interval | `unifs-support` `AppConfig` `sync.poll_interval` | Supplied to the poll planner; the crate has no default |
| Orphan safety window | `unifs-support` `AppConfig` `orphan.safety_window` | Supplied to the orphan planner; zero means every parsed age qualifies |
| Node-name bound | `unifs-types` `NodeRecord` validation | 255 Unicode scalars; suffix planning preserves it |
| Winner comparison keys | This crate | Format rule, not configuration |
| Suffix form | This crate | Format rule, not configuration |
| Upload MIME type | Caller | Passed to the provider upload port |

No configuration key is read from a file by this crate.

---

## 9. Security and privacy

| Rule | Detail |
| --- | --- |
| No secrets | The crate never receives or constructs a password, key, recovery key, token or credential blob |
| No plaintext | Change-record and envelope bytes are not inputs to any decision here; the upload port receives bytes only to pass them to the provider |
| No provider text | Errors never embed provider response text |
| Object identity | Provider object ids and structural names may appear in values and errors; they are not secrets (technical-spec.md 4.4) |
| Delete safety | A loser deletes only the caller's own object. The orphan scan deletes nothing |
| Conflict safety | A conflicting rebase returns no committable operations |
| Rollback | Envelope rollback is not detected in v1 (technical-spec.md 16 item 2); this crate does not invent a detection |
| Logging | The crate emits no tracing events; implementations that log follow technical-spec.md 4.4 |

---

## 10. External crates

| Crate | Role | Source |
| --- | --- | --- |
| thiserror | `sync::Error` | technical-spec.md 3.3 |
| unifs-types | Domain records, revisions, identifiers, `ErrorKind` | technical-spec.md 3.1 |
| unifs-support | `Clock`, `Rng`, error-kind trait | technical-spec.md 3.1 |
| unifs-provider-api | Provider trait and object information | technical-spec.md 3.1 |
| unifs-vault | Names, vault state, rotation-guard primitive | technical-spec.md 3.1 |
| proptest | Dev-dependency for winner, suffix and rebase properties | technical-spec.md 3.3 |
| unifs-provider-mock | Dev-dependency for provider integration | technical-spec.md 3.1 |
| unifs-testkit | Dev-dependency for single-poll future driving and manual clock | technical-spec.md 3.1 |

No `serde`, `ciborium`, `rusqlite`, `tokio`, `reqwest`, `tracing`, `rand` or provider implementation is added. Any further dependency requires the AGENTS.md approval path.

---

## 11. Test plan

Ordered micro-features for TDD. Each starts with a failing test verified for the right reason, then ends green and runs fmt, clippy, nextest, the dependency-rule script and deny.

| # | Name | Spec section | Layer | Key cases including edges and failures |
| --- | --- | --- | --- | --- |
| 1 | error_catalog | 7 | unit, known-answer | Every code and kind matches the fixture; codes are unique; vault, types and support errors keep code and kind; Debug and Display contain no sample secret |
| 2 | revision_candidates_and_winner | 4.1, 6.1 | unit, known-answer | Parse valid and invalid change names; earliest creation wins; equal creation uses smaller suffix; equal suffix uses smaller object id; different revision ignored; empty selection; fixture ordering |
| 3 | revision_race_resolution | 4.1, 6.2 | unit | Local wins; local loses and names the winner, own delete id and retry revision; winner at u64 maximum overflows; a losing duplicate with the same name does not delete the winner |
| 4 | envelope_selection_and_race | 4.2 | unit | Highest revision wins; equal revision earliest creation; equal creation smaller id; local wins; local loses with own delete id; envelope overflow |
| 5 | commit_verification | 4.2 | unit | Same key version and newer revision is Current; changed key version is Reencrypt with the observed version; lower revision with changed key still re-encrypts |
| 6 | numeric_suffix | 4.4, 6.5 | unit, property | Plain name; one extension; multi-dot; hidden file; ordinal 2 and 3; skip taken names; own name not taken; 255-scalar bound; oversized result fails |
| 7 | rebase_merge_and_suffix | 4.4, 6.3, 6.4 | unit | Disjoint nodes keep both; create collision suffixes; second collision gets 3; rename collision suffixes; move collision emits rename then move; local order preserved |
| 8 | rebase_conflicts | 4.4, 6.3 | unit | Same node update/rename/move/delete; move into deleted folder; missing parent; parent is file; cycle; root create; node missing; parts on folder; folder not empty; account in use; config overlap versus disjoint; rotation marker; conflict plan has no operations |
| 9 | polling_apply_and_gap | 4.5, 6.6 | unit | Contiguous winners applied in order; gap stops; no candidates idle; next poll instant; duplicate losing record ignored |
| 10 | polling_late_rebuild | 4.5, 6.6 | unit | Late earlier winner for an applied revision rebuilds; late later loser does not; first mismatch chosen; rebuild suppresses apply |
| 11 | polling_rotation | 4.5, 6.6, 6.7 | unit | Started by other pauses; already paused stays; finished resumes with one password request; started by self does not pause |
| 12 | rotation_guard | 4.6, 6.7 | unit | No pending clear; own pending clear; other pending blocked; local uncommitted blocked; open rotation by self and by other |
| 13 | orphan_scan | 4.7, 6.8 | unit | Referenced excluded; old unreferenced candidate; too recent deferred; unparsed timestamp deferred; future timestamp deferred; zero window; deterministic order; nothing is deleted |
| 14 | change_record_intent | 4.3 | unit | Next revision and base; clock value; deterministic RNG name; empty operations rejected; u64-max revision overflows |
| 15 | projection_port | 4.8 | unit | Recording adapter receives apply and rebuild; adapter error maps to the stable code |
| 16 | provider_mock_integration | 4.9 | integration | Upload through the port; find the object; build candidates; select the winner with controlled creation times; candidate parse from live object information |
| 17 | determinism_properties | 6.1, 6.5, 6.6, 6.8 | property | Winner invariant under listing permutation; suffix result never in the taken set and preserves the extension; disjoint rebase independent of local order; orphan plan invariant under listing permutation |

Coverage: 100% line coverage on winner comparison, race resolution, suffix selection, rebase conflict decisions, poll decisions and rotation guard; at least 90% line coverage on the crate overall (technical-spec.md 14 floor).

---

## 12. Fixtures

| Asset | Location | Purpose |
| --- | --- | --- |
| error_catalog.txt | crates/unifs-sync/tests/fixtures/ | Every section 7.2 code and kind, in table order |
| winner_order.txt | crates/unifs-sync/tests/fixtures/ | Creation time, suffix and object-id rows with the expected winner |
| suffixes.txt | crates/unifs-sync/tests/fixtures/ | Input name, ordinal and expected suffixed name |

Fixture rows are tab-separated, have no comments, and are read from the crate manifest directory. A mismatch is a test failure, never an automatic update.

---

## 13. Done criteria

- Every operation in section 4 is implemented and reachable from the crate root or a documented public module.
- The spec was authored before the first line of crate code.
- All 17 micro-features in section 11 were written red first and now pass; no test was weakened, skipped or deleted.
- `cargo fmt --all`, `cargo clippy -p unifs-sync --all-targets -- -D warnings`, `cargo nextest run -p unifs-sync --all-targets`, `bash scripts/check-dependency-rules.sh` and `cargo deny check` pass.
- No comments, rustdoc or spec citations exist in code, fixtures or scripts; no `unsafe`; no `unwrap`, `expect` or `panic` outside tests.
- No SQLite, runtime, filesystem, network client or concrete provider dependency appears in the crate; time and randomness are injected.
- No dependency outside section 10.
- A losing device deletes only its own object. A conflict never yields committable operations. The orphan scan never deletes.

---

## 14. Decision log

| Topic | Decision | Source |
| --- | --- | --- |
| Crate scope | Revision race, envelope race, commit verification, rebase, polling, rotation guard, orphan plan, projection and upload ports | technical-spec.md 3.1, 11 |
| Workspace dependencies | `unifs-types`, `unifs-support`, `unifs-provider-api`, `unifs-vault` | technical-spec.md 3.1 |
| External dependencies | thiserror; proptest, provider-mock and testkit dev-only | technical-spec.md 3.3 |
| Winner key | Provider creation time, then raw suffix, then provider object id | technical-spec.md 11.1; final tie refined here for determinism |
| Suffix comparison | Raw four bytes, equivalent to lowercase hexadecimal order | technical-spec.md 11.1 |
| Local clock | Never used for conflict ordering | technical-spec.md 11.1 |
| Loser effects | Delete only the caller's own object, then retry at winner revision plus one | technical-spec.md 11.1 |
| Envelope selection | Highest revision, earliest creation when equal, then object id | technical-spec.md 11.3, 12.4 |
| Envelope loser | Deletes only its own envelope object and retries on top of the winner | technical-spec.md 11.3 |
| Commit verification | Any key-version difference re-encrypts; revision-only difference does not | technical-spec.md 11.1 |
| Rebase conflicts | Fail closed: conflict list non-empty produces an empty operation list | blueprint.md 11.3; refined here for safety |
| Same-node rule | Any two-sided change to one node identity conflicts | technical-spec.md 11.2 |
| Move into deleted folder | Distinct conflict reason from a parent missing for another cause | technical-spec.md 11.2 |
| Name collision | Later change gets numeric suffix before the extension | technical-spec.md 16 item 8 |
| Extension rule | Last dot, not first and not last character; otherwise whole name is the stem | refined here for determinism |
| Name comparison | Exact and case-sensitive | refined here; virtual names are case-preserving |
| Name bound | Suffix never truncates; an oversized result is a conflict | specs/unifs-types.md 5.6 |
| Move collision | Emits a name update before the move so replay stays valid | refined here |
| Poll apply | Contiguous winners above the applied-through revision only | technical-spec.md 11.4 |
| Late winner | Any mismatch for an applied revision rebuilds; a late loser does nothing | technical-spec.md 11.4; blueprint.md 13.4 |
| Poll priority | Rebuild and rotation actions suppress apply actions | refined here |
| Rotation guard | Local uncommitted change and other-device pending both block | technical-spec.md 11.4, 16 item 12; blueprint.md 11.3 |
| Open rotation without pending summary | Treated as another device's rotation and pauses | safe direction refined here |
| Password request | Exactly once on resume after a finished rotation | blueprint.md 11.3 |
| Orphan identity | Provider object id, not object name | blueprint.md 7.2 |
| Orphan age | Parsed creation time at or beyond the window; unparsed or future creation is deferred | technical-spec.md 11.5; refined here |
| Orphan action | Report only; the plan has no delete effect | technical-spec.md 11.5 |
| Projection port | Two methods, apply and rebuild; adapter owns applied log | technical-spec.md 3.2 rule 4, 9 |
| Upload port | One final provider piece; no waiting or retry | specs/unifs-provider-api.md 6.1 |
| Error model | Stable codes and kinds; vault, types and support errors pass through | technical-spec.md 4.3 |
| Time and randomness | Injected `Clock` and `Rng`; no OS access | technical-spec.md 4.1 |
| Test organization | 17 ordered unit, property, known-answer and integration micro-features | section 11 |
| Coverage floor | 100% on decisions, 90% overall | technical-spec.md 14 |
