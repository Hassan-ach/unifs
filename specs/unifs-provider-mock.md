# unifs-provider-mock

Crate specification for the in-memory storage provider used in tests. Companion to technical-spec.md sections 3.1, 3.2, 3.3, 4.1, 4.3, 4.4, 6.1, 6.4, 10.2, 14 and 17 phase 1. Implements the traits and shared checks in specs/unifs-provider-api.md. Implements no blueprint section by itself; it stands in for blueprint.md 16 during tests.

---

## 1. Purpose and boundaries

### 1.1 What this crate does

- Implements `ProviderFactory`, `StorageProvider`, `UploadSession`, and `DownloadBody` as an in-memory, fully deterministic provider (technical-spec.md 3.1, 6.4; specs/unifs-provider-api.md §4.5–§4.8).
- Stores accounts, folders, objects, and upload sessions inside the factory value that created them.
- Injects the faults named in technical-spec.md 6.4: fail after N bytes, `RateLimited`, change quota, modify or delete an object externally, set a creation time, and drop a resumable session.
- Computes the provider MD5 checksum of finished file bytes (technical-spec.md 3.3, 6.3, 10.2 step 5).

### 1.2 What this crate must never do

- Perform network, filesystem, credential-store, or browser I/O, or read the operating-system clock or operating-system randomness (technical-spec.md 4.1, 6.4).
- Define an error type. Every failure is `provider_api::Error` (technical-spec.md 4.3; specs/unifs-provider-api.md §7).
- Redefine piece acceptance, confirmed offset, download planning, quota-to-vault mapping, or find order. Those calls use the provider-api functions (specs/unifs-provider-api.md §4.2, §4.3, §6.1–§6.4, §6.8).
- Depend on a crate other than `unifs-provider-api` for workspace types (technical-spec.md 3.1).
- Emit log events, or place file bytes, credential bytes, or token bytes in an error (technical-spec.md 4.4; specs/unifs-provider-api.md §9).
- Wipe object buffers, open a URL, or register itself in a process-wide map.
- Use `unsafe`, or `unwrap`, `expect`, or `panic` outside tests (technical-spec.md 4.1; AGENTS.md).

---

## 2. Place in the workspace

### 2.1 Dependencies

| Direction | Crate | What crosses the boundary |
| --- | --- | --- |
| Depends on | `unifs-provider-api` | Traits, validators, shared checks, `Clock`, credential and token types, and the closed error catalog (technical-spec.md 3.1; specs/unifs-provider-api.md §2.1, §4) |
| Depended on by | `unifs-app` | Constructs one factory and registers it under `gdrive` |
| Depended on by | `unifs-testkit` | Runs the provider contract suite against this implementation (technical-spec.md 6.4, 14) |
| Must not be depended on by | Engine crates other than `unifs-app`, or any `unifs-ui-*` | technical-spec.md 3.2 rule 3 |

`unifs-app` registers either this factory or the Google Drive factory under `gdrive`, never both. That rule belongs in the app spec. This crate's `identify` returns `gdrive` either way (specs/unifs-provider-api.md §4.5).

### 2.2 Parent document sections

| Section | Role in this spec |
| --- | --- |
| technical-spec.md 3.1, 3.2, 4.1 | Crate row, who may depend on it, injected clock |
| technical-spec.md 3.3, 6.3, 10.2 | `md-5` checksum computed while streaming and by this provider |
| technical-spec.md 4.3 | Reuse the provider-api error type; define none |
| technical-spec.md 6.4 | Deterministic in-memory provider and the fault list |
| specs/unifs-provider-api.md §4–§7 | Trait behavior, shared checks, and the closed catalog |
| specs/unifs-types.md 5.2, 5.3 | `gdrive`, MD5 digest length, provider timestamp bounds |

Out of scope here: OAuth, Drive HTTP, folder names of the real provider, placement, and retry waits (technical-spec.md 6.2, 6.3, 10.1, 10.4).

---

## 3. Vocabulary

| Term | Meaning |
| --- | --- |
| Factory | One `ProviderFactory` value. It owns the clock, the initial configuration, and the account registry. |
| Account | One successful authorize result. It has a display identifier, credential bytes, quota, folders, objects, sessions, and armed faults. |
| Registry | The map from credential bytes to accounts stored inside that factory. A second factory has a separate map. |
| Location folder | A folder whose id `ensure_location` has returned and which still exists. Begin upload accepts only those ids. |
| Finished object | A file created by a successful finish, or a folder created by ensure or by the insert-folder fault. Unfinished uploads are absent from stat, find, and list (specs/unifs-provider-api.md §6.6, §6.10). |
| Issued page token | A next-page token this account has already returned from list. |
| One-shot fault | An error queued for the next matching operation, then discarded. |
| Fail-after limit | A byte threshold. Crossing it once returns `provider.transient` and then the threshold is spent. |
| Pinned used | The used-byte number from the last quota state that carried one. Later object sizes move the reported used by the difference in object bytes. |

Terms defined in specs/unifs-provider-api.md §3 keep those meanings here.

---

## 4. Public contract

Trait operations meet specs/unifs-provider-api.md §4.4–§4.8. This section adds the constructor, the in-memory results, and the fault operations. Errors are `provider_api::Error`. Asynchronous trait operations complete as immediately ready standard-library futures and name no runtime type.

### 4.1 Factory construction

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| build_factory | Clock, piece alignment, range-read flag, initial quota state | Factory | The clock is the `Clock` re-exported by `unifs-provider-api` | Section 5.1. The registry is empty. Alignment and the range-read flag pass `validate_capabilities` with algorithm `md5` | provider.capabilities.alignment | None |

The constructor stores the clock. It does not take an `Rng`. Later time reads use this clock, except authorize, which uses the host clock (specs/unifs-provider-api.md §4.4, §6.12).

### 4.2 Factory trait

| Operation | Input | Output | Postconditions | Errors |
| --- | --- | --- | --- | --- |
| identify | — | Provider id | The value is `gdrive` | — |
| authorize | Host | Connected account | Section 6.2. The account is entered in this factory's registry. Display identifier and credentials pass the provider-api validators | provider.cancelled, provider.internal, plus an armed code from section 7.3 |
| restore | Credential bytes | Storage provider | Section 6.3. No network call | provider.credentials.empty, provider.credentials.too_long, provider.credentials.rejected |

Authorize does not call the host's browser. A restored provider uses the same registry entry and the same factory clock as the provider returned by authorize.

### 4.3 Storage, session, and download traits

The mock follows the matching row of specs/unifs-provider-api.md §4.6–§4.8, the check order in section 6.1, and these in-memory results.

| Operation | In-memory result |
| --- | --- |
| capabilities | The alignment, `md5`, and range-read flag fixed for that account at authorize |
| account_info | The account's display identifier and the quota state from section 6.5 |
| ensure_location | Section 6.4. Returns the kind folder's id |
| begin_upload | Section 6.6. The name is hidden until finish. Confirmed offset starts at 0 |
| resume_upload | Reopens a live session of this account. Any other token is provider.upload.session_missing |
| confirmed_offset | The durable count from section 6.6. Does not observe cancel |
| send_piece | Section 6.6 and section 6.7 |
| finish | Section 6.6. The object becomes visible and carries the MD5 of its bytes |
| open_download | `download_plan` for the current size. The plan length is fixed at open |
| read_chunk | Section 6.8 |
| stat | Visible object information, or provider.stat.not_found |
| find_by_name | Every visible child of that location with that name, in the provider-api sort key, passing `validate_find_result` |
| list_page | Section 6.9 |
| delete_object | Removes a visible object. An absent id is provider.delete.not_found |
| revoke | Section 6.10 |

A location id that `ensure_location` did not return, or that was removed later, is provider.location.not_found on begin, find, and list.

### 4.4 Fault operations

Fault operations are methods on the concrete factory. They are not part of the traits. Each takes the account's credential bytes. Unknown credential bytes return provider.credentials.rejected and change nothing.

| Operation | Input | Output | Postconditions | Errors |
| --- | --- | --- | --- | --- |
| set_quota | Quota state | Success | Section 6.5. The new state is what account info returns until the next set_quota | — |
| set_created_at | Object id, original time string | Success | The visible object's creation time is replaced. Name, id, bytes, size, checksum, and modification time stay | provider.stat.not_found, provider.object_info.timestamp |
| modify_object | Object id, new bytes | Success | Section 6.11. Creation time, id, and name stay | provider.stat.not_found, provider.internal |
| delete_external | Object id | Success | The visible object is removed. A later trait delete of that id is provider.delete.not_found | provider.stat.not_found |
| insert_folder | Parent, name, creation-time string | The new folder id | Section 6.4. The parent is the managed root or an existing folder id. The folder is visible to ensure's child listing | provider.stat.not_found, provider.object_name.invalid, provider.object_info.timestamp |
| drop_session | Upload token | Success | The session is gone. Resume, confirmed offset, send, and finish of that token return provider.upload.session_missing | provider.upload.session_missing |
| arm_failure | Operation name, catalog code, optional retry-after | Success | The next matching operation returns that code and the arm is spent | provider.internal |
| arm_fail_after_upload | Byte limit N | Success | Section 6.7. A later arm replaces an unspent limit | — |
| arm_fail_after_download | Byte limit N | Success | Section 6.8. A later arm replaces an unspent limit | — |

`arm_failure` accepts only a code listed for that operation in section 7.3. Any other code returns provider.internal and leaves the queue unchanged. Retry-after is stored only for provider.rate_limited and provider.quota_exceeded. On every other armed code it is ignored.

State faults (`set_quota`, `set_created_at`, `modify_object`, `delete_external`, `insert_folder`, `drop_session`) take effect before the call returns. One-shot faults wait for the next matching trait call.

---

## 5. Data and formats

This crate owns no vault encoding and no on-disk schema. Layouts below are the in-memory bytes a test may round-trip. Implementations do not accept a shorter or longer form of the same counter.

### 5.1 Factory configuration

| Field | Default when the caller wants the Drive stand-in | Rule |
| --- | --- | --- |
| Piece alignment | 262144 | Integer of at least 1. Zero is rejected at construction |
| Checksum algorithm | `md5` | Fixed. `validate_capabilities` is given this algorithm |
| Range reads | Enabled | The caller may disable them at construction |
| Initial quota | Finite total 16106127360, used 0 | The caller may pass any provider-api quota state instead |

Each authorize copies this alignment, range-read flag, and quota into the new account. A later change to the factory configuration does not change accounts that already exist.

### 5.2 Identifiers and credentials

Counters start at 1, increase by 1, and are never reused inside one account. Object and session counters are per account. The account counter is per factory.

| Value | Bytes | Text or integer |
| --- | --- | --- |
| Display identifier | UTF-8 | `user-` , decimal account counter, `@mock.local` |
| Credential | 9 bytes | Byte 0 is version `1`. Bytes 1 through 8 are the account counter, big-endian |
| Object id | UTF-8, at most 256 bytes | `m` followed by the decimal object counter |
| Upload token | 17 bytes | Byte 0 is version `1`. Bytes 1 through 8 are the account counter. Bytes 9 through 16 are the session counter. Both integers are big-endian |
| Page token | Decimal text, no leading zeros | The number of sorted children to skip. `0` is never issued |

Credential and token values use the provider-api types, so their `Debug` text is `[redacted]` and dropping them wipes those copies. The registry keeps its own copy of the credential bytes for lookup.

### 5.3 Clock text

A stamp reads the factory clock, or the host clock during authorize, and formats the millisecond count as exactly 24 ASCII characters: four-digit year, `-`, two-digit month, `-`, two-digit day, `T`, two-digit hour, `:`, two-digit minute, `:`, two-digit second, `.`, three-digit millisecond, `Z`. The calendar is proleptic Gregorian, UTC. The `time` crate performs the conversion. The string is given to `ProviderTimestamp::from_provider_string`. The count 0 formats as `1970-01-01T00:00:00.000Z`.

A failed clock read returns provider.internal and leaves account state unchanged.

### 5.4 Folder names and object fields

| Folder | Name | Parent |
| --- | --- | --- |
| Managed root | `unifs` | None |
| Data | `data` | Root |
| Vault | `vault` | Root |
| Recovery | `recovery` | Root |

These names are stable for data created by this crate. They are not the Google Drive folder names.

A folder object has size 0 and no checksum. A finished file has size equal to the declared upload size, the name given to begin, creation and modification times from section 5.3 unless a fault replaced the creation time, and a checksum. The checksum algorithm is `md5` and the digest is the 16-byte MD5 of the stored bytes, including the empty digest for a zero-byte file.

MIME text is checked with `validate_mime_type` and then discarded. Object information has no MIME field (specs/unifs-provider-api.md §5.4).

### 5.5 Quota memory

The account stores the quota mode, the finite total when the mode is finite, the pinned used bytes when the current state has a used number, and the object-byte sum at the moment of that pin. Reported used bytes are the pinned used plus the current sum of finished file sizes minus the sum stored at the pin. Folder sizes are 0, so they do not move the sum. An unknown quota with no used number stays without a used number; later uploads do not invent one.

### 5.6 Versioning

Credential version and token version are the first byte. A buffer of legal length whose first byte is not `1`, or whose counter is not in this factory's registry, is rejected by restore or by resume as section 4.2 and section 4.3 state. There is no migration of older bytes.

---

## 6. Behavior

### 6.1 Check order

Every trait call takes the factory lock for the whole call. A poisoned lock returns provider.internal. Calls on one factory therefore run one at a time. Two factories share nothing.

For one call, the first matching step decides the result:

1. Authorize, send, read, and list: a cancel flag that is already set returns provider.cancelled. Nothing is created, stored, or returned.
2. Any operation except revoke, when the account is already revoked: provider.auth.expired.
3. Provider-api validation of the arguments. The mock returns that error unchanged. This includes `piece_accepted`, `confirmed_offset_accepted`, `download_plan`, name and MIME checks, and page-request checks.
4. Send whose offset is not the current confirmed offset: provider.upload.offset_mismatch, and no bytes are stored.
5. An armed one-shot failure for this operation: that error, and the arm is spent.
6. The operation body in the following subsections, including quota rejection and a fail-after limit.

A cancel flag that becomes set after step 1 is not observed. A send or read that passes step 1 runs to its result.

### 6.2 Authorize

1. A set cancel flag returns provider.cancelled and no connected account.
2. An armed authorize failure returns that code and no account.
3. The host clock is read. Failure returns provider.internal and no account.
4. The next display identifier and credential are allocated, validated, and stored with a copy of the factory configuration and an empty tree.
5. The connected account contains that display identifier, those credential bytes, and a storage provider for the new account.

The host clock and the factory clock are the same value when the app builds the host (specs/unifs-provider-api.md §4.4). The mock reads the host during this call and the factory clock afterward.

### 6.3 Restore

`validate_credentials` runs first. Bytes of legal length are parsed as section 5.2. A version other than `1`, a truncated counter, or a counter this factory did not authorize returns provider.credentials.rejected. The matching account returns a new storage provider for the same registry entry, including a revoked flag and the same objects. Another factory's restore of those same bytes returns provider.credentials.rejected.

### 6.4 Ensure location and inserted folders

The root name and the three kind names are section 5.4. Ensure follows specs/unifs-provider-api.md §6.5: list children of that name, keep the earliest by the provider-api helper, create one folder only when the list is empty, list again, and leave losing duplicates in place. Creation and modification times of a folder created here come from the factory clock. A second ensure, while the winner still exists, returns the same id.

`insert_folder` adds one child. The parent is the managed root, or a folder id that already exists. The managed root is its own selector on this fault, because ensure does not return the root id. The name passes `validate_object_name`. The creation string passes the provider-api timestamp length check; a longer string returns provider.object_info.timestamp and inserts nothing. The new folder's creation time is that string passed through `ProviderTimestamp::from_provider_string`. Its modification time equals its creation time. Its id is the next object id. An unknown parent returns provider.stat.not_found.

### 6.5 Quota

Account info returns the mode, the finite total when finite, and the reported used bytes from section 5.5.

`set_quota` replaces the mode and total. When the supplied state has a used number, that number becomes the pinned used and the pin's object sum is the current sum. When the supplied state is unknown and has no used number, the pin is cleared.

Begin upload and send piece, when the mode is finite and the reported used plus the object's declared total size is greater than the finite total, return provider.quota_exceeded with no retry-after. The session is not created on begin, and send stores nothing. Unlimited quota and unknown quota do not reject for size. Used bytes may already be greater than the total; a new object of any declared size, including zero, is then rejected. Finish does not perform this check (specs/unifs-provider-api.md §4.7).

A successful finish adds the object size to the object sum before account info is next read. Trait delete and external delete subtract it. The subtraction uses the size at the time of deletion.

### 6.6 Upload session

Begin validates the name and MIME, checks the location id, applies the quota check, and creates a session at offset 0 with the next token from section 5.2. The object is not visible.

Send stores the piece only when the whole piece is accepted. The confirmed offset then increases by the piece length. `piece_accepted` and the offset check run before any quota or fail-after decision, as section 6.1 orders them.

Finish is legal only when the confirmed offset equals the declared size, including zero. Otherwise it returns provider.upload.incomplete and the session stays open. On success the file becomes visible with the field rules in section 5.4, the session is removed, and a later resume of its token returns provider.upload.session_missing.

Abandoning a session without finish leaves no listed object. `drop_session` removes a live session and stores nothing.

A clock failure while finish is choosing stamps returns provider.internal, and the session and its bytes stay as they were.

### 6.7 Fail after N bytes on upload

An armed upload limit N is spent by the first send whose accepted end would be greater than N. Sends whose end is less than or equal to N succeed and leave the limit armed.

The failing send returns provider.transient. Its new confirmed offset is the greatest D that all of the following accept:

- D is at least the offset at the start of the call and at most that offset plus the piece length.
- D is at most N.
- `confirmed_offset_accepted` accepts D for this session's alignment and declared size.

When no such D is greater than the starting offset, the offset stays. The stored addition is the prefix of the supplied piece whose length is the difference between the new offset and the starting offset. The rest of the piece is not stored. The session remains open.

### 6.8 Download and fail after N bytes on download

Open of an absent id returns provider.download.not_found before `download_plan`. A rejected plan returns that plan's error and opens no body. An empty plan yields a body whose reads succeed with no bytes. A window plan records the start, the maximum length, and the object size used to build the plan. Later growth of the object does not extend the plan (specs/unifs-provider-api.md §6.10).

Each successful read returns the next bytes of that window from the object's current contents, at most the caller's maximum and at most the bytes still in the plan. The maximum is checked by the provider-api chunk-size rule first.

When the object no longer contains a byte the plan still has to deliver, the read returns provider.download.short and no further read of that body succeeds. Bytes already returned stay returned.

An armed download limit is attached to the next body opened after the arm, and opening spends that assignment. A read that starts when that body has already returned N bytes returns provider.transient and no bytes, and the body's limit is spent. A read that starts below N returns at most N minus the bytes already returned, so one successful read does not pass N. The following read is the one that returns provider.transient. After that spent failure, a later read continues at the next plan byte.

### 6.9 List pages

Children of the location are sorted by the provider-api find sort key: creation time, then name bytes, then object id bytes. An absent or empty token skips zero children. A non-empty token of legal length that is not in the issued set returns provider.internal and no page. A token that was issued skips that many children in the current sorted list. When the skip is greater than the current child count, the page is empty and has no next token.

The page contains at most the caller's page size. When further children remain, the next token is the decimal of the new skip, without leading zeros, and that exact text is added to the issued set. List order is stable for a given set of children. The contract suite does not require this order (specs/unifs-provider-api.md decision log); this crate's own tests do.

### 6.10 Revoke

The first revoke marks the account revoked and leaves folders, objects, sessions, and credential bytes in place. A second revoke succeeds. After the first success, every later trait operation on that account except revoke returns provider.auth.expired, including capabilities. Restore of the same credential returns a provider that is already revoked. Fault operations still update the registry.

### 6.11 External modify and creation time

`modify_object` replaces the bytes of a visible object, sets the size to the new length, replaces the checksum with the MD5 of the new bytes, and sets the modification time from the factory clock. A folder gains a checksum by this path. The id, name, and creation time stay. A clock failure returns provider.internal and leaves the object unchanged.

`set_created_at` replaces only the creation time. A string longer than 64 bytes returns provider.object_info.timestamp and leaves the object unchanged. The string is stored through `ProviderTimestamp::from_provider_string`, parsed or not.

Both operations, and `delete_external`, return provider.stat.not_found when the id is not a visible object. They do not see an unfinished upload.

### 6.12 Concurrency and crash points

The factory, storage provider, and cancel flag are safe to share. The session is exclusively borrowed by send and consumed by finish. The download body is exclusively borrowed by read (specs/unifs-provider-api.md §6.9).

There is no journal and no durable store past the factory's memory. After a successful send, the confirmed offset and the stored prefix survive a later failed send, as section 6.7 states. Resume reports that offset and no further byte (specs/unifs-provider-api.md §6.11).

---

## 7. Errors

### 7.1 Error type

This crate defines no error enum and no error code (technical-spec.md 4.3). Constructors, kinds, and context are the closed catalog in specs/unifs-provider-api.md §7.

### 7.2 Situations

| Situation | Code |
| --- | --- |
| Cancel flag already set on authorize, send, read, or list | provider.cancelled |
| Clock read failed, lock poisoned, or `arm_failure` given a code the operation does not allow | provider.internal |
| Credential length invalid | provider.credentials.empty or provider.credentials.too_long |
| Credential bytes this factory did not issue | provider.credentials.rejected |
| Unknown, dropped, or already finished upload token | provider.upload.session_missing |
| Piece, offset, download plan, find order, list shape, name, or MIME rejection | The code returned by that provider-api check |
| Finite quota would be exceeded on begin or send | provider.quota_exceeded, with no retry-after |
| Armed rate limit or armed quota failure | provider.rate_limited or provider.quota_exceeded, with the armed retry-after when one was supplied |
| Upload or download fail-after limit | provider.transient |
| Absent id on stat, or a state fault aimed at an unknown visible id | provider.stat.not_found |
| Absent id on open | provider.download.not_found |
| Absent id on trait delete | provider.delete.not_found |
| Location id not currently returned by ensure | provider.location.not_found |
| Account revoked, on every operation except revoke | provider.auth.expired |
| Legal page token this account did not issue | provider.internal |
| Body cannot deliver a byte of its fixed plan | provider.download.short |
| Finish while the confirmed offset is not the declared size | provider.upload.incomplete |

The Google Drive provider spec must map Drive's invalid page token response to provider.internal as well.

### 7.3 Codes an arm_failure may use

The arm is refused with provider.internal when the code is outside this list.

| Operation | Codes |
| --- | --- |
| authorize | provider.cancelled, provider.authorize.browser_failed, provider.authorize.url_invalid, provider.auth.expired, provider.rate_limited, provider.quota_exceeded, provider.transient, provider.display_identifier.invalid, provider.credentials.empty, provider.credentials.too_long |
| capabilities | provider.capabilities.alignment |
| account_info | provider.auth.expired, provider.rate_limited, provider.transient, provider.display_identifier.invalid |
| ensure_location | provider.auth.expired, provider.rate_limited, provider.quota_exceeded, provider.transient, provider.object_id.invalid |
| begin_upload | provider.object_name.invalid, provider.mime_type.invalid, provider.location.not_found, provider.auth.expired, provider.rate_limited, provider.quota_exceeded, provider.transient |
| resume_upload | provider.upload_token.empty, provider.upload_token.too_long, provider.upload.session_missing, provider.auth.expired, provider.transient |
| confirmed_offset | provider.upload.session_missing, provider.upload.confirmed_offset, provider.auth.expired, provider.transient |
| send_piece | provider.cancelled, provider.upload.piece_rule, provider.upload.offset_mismatch, provider.upload.session_missing, provider.auth.expired, provider.rate_limited, provider.quota_exceeded, provider.transient |
| finish | provider.upload.incomplete, provider.upload.session_missing, provider.checksum.invalid, provider.auth.expired, provider.rate_limited, provider.transient, provider.object_id.invalid, provider.object_name.invalid, provider.object_info.timestamp |
| open_download | provider.download.not_found, provider.download.range_unsupported, provider.download.range_empty, provider.auth.expired, provider.rate_limited, provider.transient |
| read_chunk | provider.cancelled, provider.download.chunk_size, provider.download.short, provider.auth.expired, provider.rate_limited, provider.transient |
| stat | provider.stat.not_found, provider.auth.expired, provider.rate_limited, provider.transient, provider.object_id.invalid, provider.object_name.invalid, provider.object_info.timestamp, provider.checksum.invalid |
| find_by_name | provider.object_name.invalid, provider.location.not_found, provider.find.unsorted, provider.find.duplicate_id, provider.auth.expired, provider.rate_limited, provider.transient |
| list_page | provider.cancelled, provider.list.page_size, provider.list.page_token.too_long, provider.list.page_too_large, provider.list.duplicate_id, provider.location.not_found, provider.auth.expired, provider.rate_limited, provider.transient |
| delete_object | provider.delete.not_found, provider.auth.expired, provider.rate_limited, provider.quota_exceeded, provider.transient |
| revoke | provider.transient, provider.rate_limited |

### 7.4 Bus boundary

This crate does not assemble the bus envelope (technical-spec.md 4.3; specs/unifs-provider-api.md §7.3).

---

## 8. Configuration

| Concern | Owner | Detail |
| --- | --- | --- |
| Alignment, range reads, initial quota, clock | `build_factory` arguments | Section 5.1. Not a `config.toml` key |
| Page size and read maximum | The trait caller | specs/unifs-provider-api.md §8. This crate adds no default |
| Folder names | This crate | Section 5.4, stable for stored mock objects |
| Which factory is `gdrive` in the process | `unifs-app` | One of this crate or `unifs-provider-gdrive`, never both |
| Retry waits | `unifs-support` | This crate only returns the kind and an optional retry-after |

---

## 9. Security and privacy

| Rule | Detail |
| --- | --- |
| No log events | The crate does not emit tracing events, so file bytes, credential bytes, and token bytes cannot appear in a log line from this crate |
| Errors | Context is the provider-api numeric context only. A content byte, credential byte, token byte, display identifier, and URL never appear |
| Credentials and tokens | Held in the provider-api types. Those types redact `Debug` and wipe their copies on drop. The registry copy exists so restore can find the account |
| Object bytes | Ordinary memory for the life of the factory. This crate does not wipe them |
| Display identifier | Present on account info and redacted by the provider-api type |
| Visible in `Debug` of object information | Names, ids, sizes, checksum digests, and timestamps, as the provider-api types define |

---

## 10. External crates

| Crate | Role | Source |
| --- | --- | --- |
| `unifs-provider-api` | Traits, checks, clock, errors | technical-spec.md 3.1 |
| `md-5` | MD5 of finished and modified file bytes | technical-spec.md 3.3 |
| `time` | UTC conversion of a millisecond count to the section 5.3 text | technical-spec.md 3.3 |
| `proptest` | Dev-dependency for the fail-after offset property | technical-spec.md 3.3 |

No `thiserror`, `zeroize`, `tokio`, `reqwest`, `tracing`, or direct `unifs-support` dependency is added. No other dependency without user approval (AGENTS.md).

---

## 11. Test plan

Ordered micro-features for TDD. Each begins with a failing test, verified for the right reason, and ends with fmt, clippy, nextest, and the dependency-rule check for this crate. An item uses only behavior covered by earlier items. Layers follow technical-spec.md 14. The shared contract suite stays in `unifs-testkit` (technical-spec.md 6.4).

| # | Name | Spec section | Layer | Key cases |
| --- | --- | --- | --- | --- |
| 1 | identify | 4.2 | unit | The only returned id is `gdrive` |
| 2 | authorize_accounts | 5.2, 6.2 | unit | A set cancel flag returns provider.cancelled and no account; the next accounts are `user-1@mock.local` and `user-2@mock.local`; credentials are 9 bytes and their `Debug` text is `[redacted]` |
| 3 | restore_credentials | 5.2, 6.3 | unit | Empty and 4097-byte credentials use the length codes; an unknown 9-byte blob is provider.credentials.rejected; a second factory's restore of the first factory's credential bytes is provider.credentials.rejected |
| 4 | capabilities | 4.1, 5.1 | unit | Default alignment 262144, algorithm `md5`, ranges enabled; alignment 1 and ranges disabled; alignment 0 is rejected at construction with provider.capabilities.alignment |
| 5 | quota_state | 5.5, 6.5 | unit | Default finite total 16106127360 and used 0; unlimited; unknown with used; unknown without used. No upload |
| 6 | clock_failure | 5.3, 6.2 | unit | Authorize when the host clock fails returns provider.internal and no account |
| 7 | ensure_location | 5.4, 6.4 | unit | First call creates `unifs` and the kind folder; the second call returns the same id; a folder inserted under the managed root with an earlier creation time and the same name becomes the winner; the later folder remains |
| 8 | upload_and_md5 | 5.4, 6.6 | unit, known-answer | Hidden from stat, find, and list until finish; a zero-byte object has the empty MD5; a short final piece finishes; the `abc` MD5 matches the fixture |
| 9 | piece_and_finish_rules | 6.1, 6.6 | unit | Empty, misaligned, and past-end pieces return the shared piece-rule details and store nothing; a mismatched offset stores nothing; finish before the declared size returns provider.upload.incomplete and leaves the session open |
| 10 | resume_and_drop | 4.3, 6.6 | unit | Resume continues at the confirmed offset; an unknown token, a dropped session, and a token whose finish already succeeded return provider.upload.session_missing |
| 11 | restore_same_store | 6.3 | unit | After a finished upload, restore of that credential stats the same object id and bytes; the other factory still rejects those credential bytes |
| 12 | quota_enforcement | 6.5 | unit | A pin followed by a finished upload moves used by section 5.5; begin that would pass a finite total returns provider.quota_exceeded with no retry-after and creates no session; the same declared size is accepted when the quota is unlimited |
| 13 | object_clock_stamps | 5.3, 6.6, 6.11 | unit, known-answer | The finished object's creation and modification text is the formatted clock count; a creation-time fault changes creation only; a 65-byte string returns provider.object_info.timestamp and changes nothing |
| 14 | download | 6.8 | unit | No range reads the whole object; a start at or beyond the size is an empty success; maximum length 0 is provider.download.range_empty; ranges disabled returns provider.download.range_unsupported; a missing id is provider.download.not_found |
| 15 | fail_after_n | 6.7, 6.8 | unit, property | The failing send returns provider.transient; the new offset passes `confirmed_offset_accepted`, stays inside the attempted piece, and is at most N; the stored prefix has that added length; a download body returns at most N bytes and the next read returns provider.transient with no new bytes; a later read continues |
| 16 | find_duplicates | 4.3, 6.9 | unit | Two finished objects with one name are returned in sort-key order; the other location does not contain them; an unfinished upload is absent |
| 17 | list_pages | 5.2, 6.9, 7.2 | unit | The caller's page size limits the page; the next token continues in sort-key order; a legal token this account did not issue, including `0`, returns provider.internal; a 1025-byte token uses provider.list.page_token.too_long; a set cancel flag returns provider.cancelled and no page |
| 18 | delete_object | 4.3, 6.5 | unit | Delete removes the object and subtracts its size from reported used; a second delete returns provider.delete.not_found |
| 19 | external_modify | 6.8, 6.11 | unit | The new size, MD5, and modification time change; id, name, and creation time stay; an unknown id returns provider.stat.not_found; external delete then makes stat return provider.stat.not_found; a shrink after open makes the next read return provider.download.short |
| 20 | revoke | 6.10 | unit | The second revoke succeeds; a later stat returns provider.auth.expired; the object remains; restore of the same credential is already revoked |
| 21 | armed_faults | 4.4, 7.3 | unit | One-shot provider.rate_limited on account info, with a retry-after and without one; the following account info succeeds; arming provider.rate_limited on capabilities returns provider.internal and the following capabilities call still succeeds |
| 22 | cancel_before_change | 6.1 | unit | A flag set at the start of send returns provider.cancelled and leaves the confirmed offset unchanged; a flag set at the start of read returns provider.cancelled and adds no bytes |
| 23 | no_log_events | 9 | security | A capturing subscriber records no events across authorize, upload, and download; rendered provider errors contain none of the uploaded bytes |

Coverage: full line coverage of quota arithmetic, session offset updates, and fail-after selection; at least 85% line coverage for the crate (technical-spec.md 14).

---

## 12. Fixtures

| Asset | Location | Purpose |
| --- | --- | --- |
| md5_vectors.txt | crates/unifs-provider-mock/tests/fixtures/ | Empty bytes, digest `d41d8cd98f00b204e9800998ecf8427e`; bytes `abc`, digest `900150983cd24fb0d6963f7d28e17f72` |
| clock_stamps.txt | crates/unifs-provider-mock/tests/fixtures/ | Millisecond count 0 and one non-zero count, each with the 24-character section 5.3 text |
| credential_layout.txt | crates/unifs-provider-mock/tests/fixtures/ | Account 1 as version byte `1` and eight big-endian bytes |

No binary golden file exists for this crate. The contract-suite fixtures live in `unifs-testkit` (technical-spec.md 6.4; specs/unifs-provider-api.md §12).

---

## 13. Done criteria

- Every operation in sections 4.1 through 4.4 is implemented and reachable from the library root or a documented public module.
- All 23 micro-features in section 11 were written red first, now pass, and followed the TDD cycle in AGENTS.md.
- Failing tests were never weakened, skipped, or deleted to obtain a green build.
- The shared contract suite is not claimed as done by this crate. It is done when `unifs-testkit` runs it against this factory.
- Workspace checks pass: cargo fmt, cargo clippy with warnings denied, cargo nextest, cargo deny, cargo audit, coverage at the section 11 floor, and the dependency-rules script.
- No `unwrap`, `expect`, or `panic` outside tests; no `unsafe`; no network, filesystem, browser, or runtime type.
- The dependency manifest matches section 10 exactly.
- The spec stays consistent with blueprint.md, technical-spec.md, specs/unifs-types.md, specs/unifs-support.md, and specs/unifs-provider-api.md.

---

## 14. Decision log

| Topic | Decision | Source |
| --- | --- | --- |
| Trait surface | Factory, storage provider, upload session, and download body | technical-spec.md 6.1; specs/unifs-provider-api.md §4 |
| Error type | None. Reuse `provider_api::Error` | technical-spec.md 4.3; user correction |
| Provider id | `identify` returns `gdrive` | specs/unifs-provider-api.md §4.5; user Q1 A |
| App registration | The composition root registers either this factory or the Drive factory under `gdrive`, never both | user Q1 A |
| Registry | Inside the factory value. Factories do not share a map | user correction |
| Clock | Re-exported `Clock`, stored on the factory. Authorize reads the host clock. A failed read is provider.internal | specs/unifs-provider-api.md §4.4, §6.12 |
| Randomness | No `Rng`. Counters supply ids, tokens, and credentials | specs/unifs-provider-api.md §4.5; confirmed decision |
| Stamps | 24-character UTC text from the millisecond count via `time` | confirmed decision |
| Authorize | No browser call. Display identifiers `user-N@mock.local`. Credentials are 9 bytes as section 5.2 | confirmed decision |
| Capabilities | Default alignment 262144, `md5`, range reads on. Configurable at construction | technical-spec.md 6.3; specs/unifs-provider-api.md §5.3 |
| Initial quota | Finite 16106127360 used 0, or a caller-supplied quota state | confirmed decision |
| Folder names | `unifs`, `data`, `vault`, `recovery` | confirmed decision |
| Shared checks | Call the provider-api validators and rules; return their errors | user correction |
| Checksum | MD5 via `md-5`. Folders have none until an external modify | technical-spec.md 3.3, 10.2; user Q2 A |
| MIME | Validated and discarded | specs/unifs-provider-api.md §5.4 |
| Upload visibility and zero-byte finish | Hidden until finish. Zero-byte is begin then finish | specs/unifs-provider-api.md §4.7, §6.6 |
| Quota arithmetic | Section 5.5 pin formula | confirmed decision |
| Quota rejection | Finite overflow on begin and send only, with no retry-after | specs/unifs-provider-api.md §4.6, §4.7 |
| Delete of a missing object | provider.delete.not_found | specs/unifs-provider-api.md §4.6 |
| Revoke | Idempotent. Objects remain. Later operations return provider.auth.expired. Restore stays revoked | specs/unifs-provider-api.md §4.6, §6.10 |
| Find and list order | Find uses the required sort key. List uses the same key for stability. The contract suite does not require list order | specs/unifs-provider-api.md §6.4 and decision log |
| Unknown page token | Legal length, not issued by this account: provider.internal | user Q1 A |
| Drive page token | The gdrive spec must map Drive's invalid page token response to provider.internal | user Q1 A |
| Download | `download_plan`. Missing id before planning. A shrunken object yields provider.download.short | specs/unifs-provider-api.md §6.3, §6.10 |
| Cancel | Observed only when already set at the start of authorize, send, read, or list | specs/unifs-provider-api.md §6.7; confirmed decision |
| Lock | One lock per factory. Poison is provider.internal | confirmed decision |
| Faults | State faults apply immediately. One-shot arms use section 7.3 only. Fail-after is section 6.7 and section 6.8 | technical-spec.md 6.4; user correction |
| Dropped session | provider.upload.session_missing | specs/unifs-provider-api.md §6.6 |
| External modify | Replaces bytes, size, MD5, and modification time. Keeps id, name, and creation time | technical-spec.md 6.4 |
| Object buffers | Not wiped | user correction |
| Dependencies | `unifs-provider-api`, `md-5`, `time`, and dev `proptest` | technical-spec.md 3.1, 3.3 |
| Tests | 23 micro-features in dependency order. Contract suite stays in testkit | user reorder; technical-spec.md 6.4 |
| One error enum per crate | Qualified by technical-spec.md 4.3: a contract implementation reuses the other crate's error type | user decision, commit `b00415b` |
