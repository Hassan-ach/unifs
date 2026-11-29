# unifs-provider-api

Crate specification for the storage-provider contract: factory, authorization host, per-account provider, upload session, and download body, plus the pure checks those types share. Companion to technical-spec.md sections 3.1, 3.2, 4.1, 4.3, 4.4, 6.1, 6.4, 10.2, 10.3, 10.6, 11.1, 12.1, 14 and 17 phase 1. Implements blueprint.md 16 and the content-type rule in blueprint.md 7.2. Folder names, HTTP, and OAuth endpoints stay in the provider implementations (technical-spec.md 6.2, 6.3).

---

## 1. Purpose and boundaries

### 1.1 What this crate does

- Defines `ProviderFactory`, `StorageProvider`, `AuthHost`, the upload session, the download body, and the value types those traits exchange (technical-spec.md 3.1, 6.1).
- Defines pure checks for names, capabilities, piece alignment, quota mapping, find-result order, and error-kind mapping so every implementation and `unifs-storage` share one rule (technical-spec.md 6.1, 10.2; specs/unifs-support.md 8).
- Defines the closed error catalog implementations return, mapped onto the nine stable kinds (technical-spec.md 4.3).

### 1.2 What this crate must never do

- Perform I/O: no network, filesystem, credential store, browser, OS clock, or OS randomness (technical-spec.md 4.1). Concrete providers and `unifs-app` own those.
- Depend on a concrete provider, or name Google Drive endpoints, scopes, folder names, or HTTP status codes (technical-spec.md 3.2, 6.2, 6.3).
- Store credentials, upload tokens, or objects in the vault, the database, or the credential store (technical-spec.md 7.7, 9.1; blueprint.md 6.3).
- Choose placement, retry waits, revision winners, or MIME type policy. Those belong to `unifs-storage`, `unifs-support`, and `unifs-sync` (technical-spec.md 10.1, 10.4, 11.1; blueprint.md 7.2).
- Emit log events, or put secrets, raw provider text, or URLs into error values (technical-spec.md 4.3, 4.4).
- Use tokio or any other runtime type, `unsafe`, or `unwrap`, `expect`, or `panic` outside tests (technical-spec.md 4.1, 4.6; AGENTS.md).

---

## 2. Place in the workspace

### 2.1 Dependencies

| Direction | Crate | What crosses the boundary |
| --- | --- | --- |
| Depends on | `unifs-types` | `ProviderId`, `ProviderObjectId`, `ProviderTimestamp`, `ProviderHash`, `ProviderChecksumAlg`, `ErrorKind`, display-identifier bounds (technical-spec.md 3.1; specs/unifs-types.md 5.2, 5.3, 5.5) |
| Depends on | `unifs-support` | `Clock` lent during authorization and held by concrete factories (technical-spec.md 3.1, 6.1) |
| Depended on by | `unifs-provider-gdrive`, `unifs-provider-mock` | Implement the traits |
| Depended on by | `unifs-storage`, `unifs-sync` | Call the traits; never a concrete provider (technical-spec.md 3.2) |
| Depended on by | `unifs-app` | Implements `AuthHost`, constructs concrete factories, stores the credential blob (technical-spec.md 6.1, 7.7) |
| Depended on by | `unifs-testkit` | Contract suite against the mock (technical-spec.md 6.4, 14) |
| Must not depend on | `unifs-oauth-kit`, `unifs-credstore`, `unifs-ui-*` | OAuth stays inside the provider; UI isolation (technical-spec.md 3.2, 6.2) |

### 2.2 Parent document sections

| Section | Role in this spec |
| --- | --- |
| technical-spec.md 3.1, 3.2, 4.1 | Crate row, injected provider trait, no direct I/O |
| technical-spec.md 6.1 | Factory, host, storage provider, sessions, location kinds, object information |
| technical-spec.md 6.4, 14, 17 phase 1 | Contract suite lives in testkit; this crate's tests are the pure rules |
| technical-spec.md 10.2, 10.3, 10.6 | Upload token, confirmed offset, stat-before-read, delete of a missing object |
| technical-spec.md 11.1, 16 item 15 | Provider creation time is the conflict clock; earliest created name wins for locations |
| blueprint.md 7.2, 16 | Caller-supplied content type; provider-independent engine |
| specs/unifs-types.md 1.2, 5.5 | Location kinds live here; account quota fields stay in types |
| specs/unifs-support.md 6.2, 8 | Retry consumes kinds and an optional retry-after; piece alignment is not a config key |

Out of scope here: technical-spec.md 6.2 (PKCE and loopback), 6.3 (Drive HTTP and folder names), 7 (crypto), 8 (vault encoding), 9 (SQLite), 10.1 (placement), 11.2 (rebase).

---

## 3. Vocabulary

| Term | Meaning |
| --- | --- |
| Provider factory | One value per provider kind. Identifies the provider, runs authorization, and rebuilds a provider from saved credentials (technical-spec.md 6.1). |
| Connected account | The successful result of authorization: display identifier, opaque credentials, and a working storage provider. The core assigns the account id; this crate does not. |
| Credentials | Opaque bytes the core stores under `unifs/<vault_id>/oauth/<account_id>` (technical-spec.md 7.7). This crate does not parse them. |
| Storage provider | One connected account's remote operations (technical-spec.md 6.1). |
| Location kind | Data, Vault, or Recovery. Each is a folder under that account's managed root (technical-spec.md 6.1). |
| Location id | Provider object id of one kind folder, returned by ensure location and passed back on later calls. |
| Managed root | The single parent folder the implementation resolves by its own stable name. The name is not a type in this crate (technical-spec.md 6.3; specs/unifs-types.md 8). |
| Upload session | One resumable upload of a known size. The journal stores its token (technical-spec.md 10.2). |
| Confirmed offset | How many bytes the provider has durably accepted for that session. |
| Download body | A readable byte stream for one object, optionally windowed to a range. |
| Cancel flag | A shared flag the UI sets when the user aborts. Polled by the implementation; not a runtime handle. |
| Quota state | In-memory finite, unlimited, or unknown limit, plus whatever usage the provider reported. |
| Piece alignment | Positive byte multiple reported by capabilities. Non-final pieces are exact multiples of it (technical-spec.md 6.1, 6.3). |
| Contract suite | The shared behavioral tests in `unifs-testkit`. They are not duplicated in this crate (technical-spec.md 6.4). |

---

## 4. Public contract

Pure operations have no I/O and no side effects. Trait operations are implemented in other crates; the side effects below are the contract those implementations must meet. Errors are `provider_api::Error` from section 7. Asynchronous operations complete as one future result and name no runtime type.

### 4.1 Validation

Each row rejects the input with the listed error and otherwise returns the accepted value unchanged. Bounds are in section 5.1.

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| validate_credentials | Byte sequence | Accepted credentials | — | Length is 1 to 4096 inclusive | provider.credentials.empty, provider.credentials.too_long |
| validate_upload_token | Byte sequence | Accepted token | — | Length is 1 to 8192 inclusive | provider.upload_token.empty, provider.upload_token.too_long |
| validate_object_name | Byte sequence | Accepted name | — | 1 to 255 bytes, each an ASCII letter, digit, `.`, `_`, or `-` | provider.object_name.invalid |
| validate_mime_type | Byte sequence | Accepted type | — | Section 5.1 MIME rule | provider.mime_type.invalid |
| validate_browser_url | Byte sequence | Accepted URL | — | Section 5.1 URL rule. The error carries no URL text and no numeric context (section 7.1) | provider.authorize.url_invalid |
| validate_display_identifier | Text | Accepted text | — | Meets specs/unifs-types.md 5.5: non-empty, at most 320 characters | provider.display_identifier.invalid |
| validate_capabilities | Alignment, checksum algorithm, range-read flag | Accepted capabilities | — | Alignment is at least 1; algorithm is `md5` | provider.capabilities.alignment |
| validate_object_info | Object information | Accepted value | — | Section 5.4 checks, first failure wins, in the field order given there | provider.object_id.invalid, provider.object_name.invalid, provider.object_info.timestamp, provider.checksum.invalid |
| validate_page_request | Page size, optional text token | Accepted request | — | Page size is 1 to 1000 inclusive. An absent token and an empty token both mean the first page. A present token is text, so UTF-8 is an input-type invariant; only its 1 to 1024 byte length is checked | provider.list.page_size, provider.list.page_token.too_long |
| validate_list_page | Requested page size and a page | Accepted page | Request already validated | Every item passes validate_object_info; item count is at most the page size; ids are unique inside the page; a next token passes the token rule. An empty next token is treated as absent | That item's error, or provider.list.page_too_large, provider.list.duplicate_id, provider.list.page_token.too_long |
| validate_find_result | Sequence of object information | Accepted sequence | — | Every item passes validate_object_info; ids are unique; the sequence is strictly increasing in the sort key of section 6.4 | That item's error, or provider.find.duplicate_id, provider.find.unsorted |

### 4.2 Piece, offset, and download plan

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| piece_accepted | Alignment, total size, offset, piece length | Accepted | Alignment is the capability value | Section 6.1 | provider.capabilities.alignment, provider.upload.piece_rule |
| confirmed_offset_accepted | Alignment, total size, offset | Accepted | Alignment is the capability value | Section 6.2 | provider.capabilities.alignment, provider.upload.confirmed_offset |
| download_plan | Capabilities, object size, optional range | Plan from section 5.5 | Capabilities already validated | Section 6.3. Does not read bytes | provider.download.range_unsupported, provider.download.range_empty |

### 4.3 Ordering and quota mapping

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| earliest_objects | Sequence of object information | Subsequence | Each item passes validate_object_info | Section 6.4. Empty input returns an empty subsequence | — |
| quota_vault_fields | Quota state | Optional total bytes and optional used bytes | Section 5.2 | Section 6.8. Does not write an account record | — |
| error_kind_of | Error reference | `ErrorKind` | — | Section 7.2, total for every variant | — |
| retry_after_ms | Error reference | Optional millisecond count | — | `Some` only for provider.rate_limited, provider.quota_exceeded and provider.daily_limit when the value is present, including zero. Every other error returns none | — |

### 4.4 Cancel flag and authorization host

`CancelFlag` is safe to share across threads. `is_cancelled` takes no input, returns a boolean, and has no side effect. True means the user has aborted.

`AuthHost` is lent only for the duration of authorize. The composing crate puts the factory's clock on the host.

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| open_url | URL bytes | Success | validate_browser_url succeeds | The system browser is asked to open that URL. On failure the browser is not left as the caller's success | provider.authorize.browser_failed | May open the system browser |
| cancel_flag | — | The flag | — | Same flag the caller can set | — | — |
| clock | — | `Clock` | — | The factory's clock, not a second time source | — | — |

The host does not log the URL (technical-spec.md 4.4).

### 4.5 Provider factory

The concrete factory is built by `unifs-app` with its clock, its `Rng`, and provider-local configuration. Those are not trait parameters. The factory is safe to share. One factory may authorize any number of accounts. v1 `identify` returns `gdrive` and no other `ProviderId` (specs/unifs-types.md 5.2). The mock identifies as `gdrive` for the same reason.

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| identify | — | `ProviderId` | — | The value is `gdrive` | — | — |
| authorize | Host | Connected account | Host clock is the factory clock | Section 6.7. Display identifier and credentials pass section 4.1. Intermediate authorization codes and URLs are wiped and are not part of the result | provider.cancelled, provider.authorize.browser_failed, provider.authorize.url_invalid, provider.auth.expired, provider.rate_limited, provider.quota_exceeded, provider.transient, provider.display_identifier.invalid, provider.credentials.empty, provider.credentials.too_long | Asynchronous. May use the host browser and the network. Writes no credential store and no vault |
| restore | Credential bytes | Storage provider | — | Local only. Length failures use section 4.1. Bytes of legal length that the implementation cannot interpret return provider.credentials.rejected. No network call is made | provider.credentials.empty, provider.credentials.too_long, provider.credentials.rejected | None |
| restore_with_credential_update | Credential bytes, optional credential-update sink | Storage provider | — | Same as restore; the sink receives a newly encoded credential blob whenever the provider rotates the refresh token | provider.credentials.empty, provider.credentials.too_long, provider.credentials.rejected | None |

A restored provider uses the factory clock for any later time reading. Randomness, when a later implementation needs it, uses the factory `Rng`.

### 4.6 Storage provider

Safe to share. Calls that name different sessions or different download bodies may overlap. Section 6.9 covers one session. Capabilities may be answered from constants. Account info, ensure, find, list, stat, download, delete, and revoke report the provider's current remote state, not a value cached at authorize (blueprint.md 1.3, technical-spec.md 10.1).

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| capabilities | — | Capabilities | — | Passes validate_capabilities | provider.capabilities.alignment | — |
| account_info | — | Display identifier and quota state | — | Display identifier passes validate_display_identifier. Quota matches section 5.2 | provider.auth.expired, provider.rate_limited, provider.transient, provider.display_identifier.invalid | Asynchronous remote read |
| ensure_location | Location kind | Location id | — | Section 6.5. The id passes the provider-object-id bounds | provider.auth.expired, provider.rate_limited, provider.quota_exceeded, provider.transient, provider.object_id.invalid | Asynchronous. May create the managed root and the kind folder. Does not delete duplicate folders |
| begin_upload | Location id, object name, total size, MIME type | Upload session | Name and MIME pass section 4.1. Location id is one previously returned for this account, unless it was removed remotely | A new upload is started even when the name already exists. Confirmed offset is 0. The token passes validate_upload_token. The name is not visible to stat, find, or list until finish succeeds | provider.object_name.invalid, provider.mime_type.invalid, provider.location.not_found, provider.auth.expired, provider.rate_limited, provider.quota_exceeded, provider.transient | Asynchronous. Reserves a remote upload only |
| resume_upload | Upload token | Upload session | Token passes validate_upload_token | Confirmed offset passes confirmed_offset_accepted for that session's alignment and total size. An unknown or expired token is provider.upload.session_missing | provider.upload_token.empty, provider.upload_token.too_long, provider.upload.session_missing, provider.auth.expired, provider.transient | Asynchronous. Does not send file bytes |
| open_download | Provider object id, optional range | Download body | — | Section 6.3 and section 6.10. The object id is the primary pointer (blueprint.md 7.2) | provider.download.not_found, provider.download.range_unsupported, provider.download.range_empty, provider.auth.expired, provider.rate_limited, provider.transient | Asynchronous open. Does not take a cancel flag |
| stat | Provider object id | Object information | — | Passes validate_object_info. An absent object is provider.stat.not_found. Unfinished uploads are absent | provider.stat.not_found, provider.auth.expired, provider.rate_limited, provider.transient, plus section 4.1 object-info errors | Asynchronous remote read |
| find_by_name | Location id, object name | Sequence of object information | Name passes validate_object_name | Every current object with that name in that location, including zero matches. The sequence passes validate_find_result. Unfinished uploads are omitted. An unknown location id is provider.location.not_found | provider.object_name.invalid, provider.location.not_found, provider.find.unsorted, provider.find.duplicate_id, provider.auth.expired, provider.rate_limited, provider.transient | Asynchronous remote read |
| list_page | Location id, page request, cancel flag | One page | Page request passes validate_page_request | Section 6.7. The page passes validate_list_page. Unfinished uploads are omitted. Absent next token means there is no following page | provider.cancelled, provider.list.page_size, provider.list.page_token.too_long, provider.list.page_too_large, provider.list.duplicate_id, provider.location.not_found, provider.auth.expired, provider.rate_limited, provider.transient | Asynchronous remote read |
| delete_object | Provider object id | Success | — | The object is permanently removed, not moved to trash (technical-spec.md 6.1, 6.3). Other objects that share its name remain. An object that is already absent yields provider.delete.not_found. `unifs-storage` treats that as success (technical-spec.md 10.6) | provider.delete.not_found, provider.auth.expired, provider.rate_limited, provider.quota_exceeded, provider.transient | Asynchronous permanent delete |
| revoke | — | Success | — | Remote authorization is removed. Objects, folders, and bytes remain. A second call succeeds. After the first success, every later operation on this provider except a further revoke returns provider.auth.expired | provider.transient, provider.rate_limited | Asynchronous remote revoke. Does not delete objects and does not write the credential store |

Non-master accounts use only Data as a caller rule (technical-spec.md 6.1). The provider still performs Vault and Recovery when asked. Refusing those kinds is `unifs-app`'s job.

### 4.7 Upload session

A session is `Send`. `send_piece` takes exclusive mutable access to the session and `finish` consumes it, so overlapping mutating calls are impossible by construction (section 6.9). The token operation is synchronous and returns the same bytes for the life of the session. The confirmed-offset operation is asynchronous, returns the durable count, and does not take a cancel flag.

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| send_piece | Exclusive session, offset, piece bytes, cancel flag | New confirmed offset | piece_accepted holds for this alignment, total size, offset, and piece length. Offset equals the confirmed offset observed for this call | Section 6.6 and section 6.7 | provider.cancelled, provider.upload.piece_rule, provider.upload.offset_mismatch, provider.upload.session_missing, provider.auth.expired, provider.rate_limited, provider.quota_exceeded, provider.transient | Asynchronous. On success the entire piece is durable and the new offset equals the previous offset plus the piece length |
| finish | Owned session | Object information | Confirmed offset equals the total size, which includes the zero-length upload | Object information passes validate_object_info. Size equals the total size. Name equals the name given to begin. The checksum is present only when the provider has one. The session is consumed | provider.upload.incomplete, provider.upload.session_missing, provider.checksum.invalid, provider.auth.expired, provider.rate_limited, provider.transient, plus section 4.1 object-info errors | Asynchronous. Makes the object visible to stat, find, and list |

Calling finish when the confirmed offset is not the total size returns provider.upload.incomplete and leaves the session open. A zero-length upload is begin, then finish, with no send.

### 4.8 Download body

A body is `Send`. Reads on one body do not overlap. The size fixed at open is the size used below.

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| read_chunk | Maximum byte count, cancel flag | A byte sequence | Maximum count is 1 to 16777216 inclusive | Section 6.3 and section 6.7. The sequence is no longer than the maximum. Empty means this body has already delivered its plan | provider.cancelled, provider.download.chunk_size, provider.download.short, provider.auth.expired, provider.rate_limited, provider.transient | Asynchronous read |

Delivered bytes across successful reads equal the plan length: zero when the plan is empty, otherwise the smaller of the range maximum and the bytes from the start offset through the end of the object. A body that ends before that count returns provider.download.short and no further successful bytes. Bytes already returned on earlier reads stay returned.

---

## 5. Data and formats

This crate owns no vault encoding, no credential-store layout, and no on-disk schema. Credentials and upload tokens are opaque to every crate except the implementation that created them. Numeric limits below are the contract; implementations truncate nothing.

### 5.1 Bounds

| Value | Bound |
| --- | --- |
| Credentials | 1 to 4096 bytes |
| Upload token | 1 to 8192 bytes |
| Object name | 1 to 255 bytes; each byte is `A`–`Z`, `a`–`z`, `0`–`9`, `.`, `_`, or `-` |
| MIME type | 1 to 255 bytes; each byte is in the inclusive range 33 to 126; exactly one `/`; at least one byte on each side of it |
| Browser URL | 1 to 4096 bytes. An address that begins with `https://` is accepted. An `http` address is accepted only when the host is exactly `127.0.0.1` or `localhost` and that host ends at the end of the string, a slash, a colon, a question mark, or a hash. A longer name that only begins with one of those hosts is rejected. No other form is accepted |
| Page size | 1 to 1000 items |
| Page token | Text input, absent, or 1 to 1024 bytes. UTF-8 is guaranteed by the text type, so invalid UTF-8 cannot be represented. Empty is the same as absent on input and on a returned next token |
| Read chunk maximum | 1 to 16777216 bytes |
| Provider object id | specs/unifs-types.md 4.2: UTF-8, at most 256 bytes |
| Display identifier | specs/unifs-types.md 5.5 |
| Provider timestamp text | specs/unifs-types.md 5.3: original string at most 64 bytes |
| Checksum | Absent, or `md5` with a 16-byte digest (specs/unifs-types.md 5.2, 5.3) |

### 5.2 Quota state

| State | Fields | Invariant |
| --- | --- | --- |
| Finite | Total bytes and used bytes | Both are present. Used bytes may be greater than total bytes |
| Unlimited | Used bytes | A finite total is not stored |
| Unknown | Optional used bytes | No finite total is claimed |

Account info carries one state plus the display identifier. Free-space arithmetic is `unifs-storage`'s job.

### 5.3 Capabilities

| Field | Meaning |
| --- | --- |
| Piece alignment | Integer of at least 1 byte |
| Checksum algorithm | `md5` in v1 |
| Range reads | Whether open_download accepts a range |

The Drive alignment of 262144 bytes is a `unifs-provider-gdrive` value reported through this field (technical-spec.md 6.3). It is not a constant of this crate.

### 5.4 Object information

Field order for validation and for section 12 fixtures:

| # | Field | Required | Rule |
| --- | --- | --- | --- |
| 1 | Provider object id | yes | Section 5.1 |
| 2 | Name | yes | Section 5.1 object-name rule |
| 3 | Size | yes | Any 64-bit unsigned byte length |
| 4 | Creation time | yes | `ProviderTimestamp` bounds in specs/unifs-types.md 5.3 |
| 5 | Modification time | yes | Same bounds. No required order against creation time |
| 6 | Checksum | no | Section 5.1 checksum rule |

Creation time is the provider's time and is the one `earliest_objects` reads (technical-spec.md 6.1, 11.1). This crate does not parse vendor time strings; the implementation fills `ProviderTimestamp`.

### 5.5 Page, range, and download plan

A page is a sequence of object information plus an optional next token.

A range is a start offset and a maximum length. The maximum length is at least 1 when the range is present.

A download plan is one of:

| Plan | Meaning |
| --- | --- |
| Empty | The start offset is at or beyond the object size. The body delivers zero bytes and succeeds |
| Window | Start offset is inside the object. The body delivers at most the maximum length, and at most the bytes remaining in the object |
| Rejected | Section 6.3 produced an error. No body is opened |

### 5.6 Credentials, tokens, and connected account

Credentials and upload tokens are distinct types. The holder can read the bytes until the value is dropped or wiped, which is how the core writes the credential store. Both wipe their bytes on drop. After a wipe, a read returns the same length filled with zeroes. Both formats of `Debug` are the fixed text `[redacted]` and nothing else. Cloning is explicit because the core must keep the blob the provider also holds; each clone wipes its own bytes.

A connected account holds the display identifier, the credentials, and the storage provider. It does not hold an account id, a role, or a quota snapshot. Quota is read afterwards through account info.

### 5.7 Location kind

The in-memory values are Data, Vault, and Recovery, in that order for fixtures. There is no integer wire code in this crate. Which provider folder name each kind uses is fixed by the implementation for the life of data stored with that implementation (technical-spec.md 6.3).

### 5.8 Versioning

No format version lives in this crate. A credential or token blob may carry a version inside the opaque bytes. Bytes that pass the length check and still cannot be interpreted become provider.credentials.rejected or provider.upload.session_missing, as section 4.5 and section 4.6 state.

---

## 6. Behavior

### 6.1 Piece rule

`piece_accepted` applies these checks in order. The first failure returns.

1. Alignment of 0 returns provider.capabilities.alignment.
2. A piece length of 0 returns provider.upload.piece_rule with detail `empty_piece`.
3. When the offset plus the piece length is not representable as a 64-bit unsigned value, the result is provider.upload.piece_rule with detail `overflow`.
4. When that sum is greater than the total size, the result is provider.upload.piece_rule with detail `past_end`.
5. When that sum is less than the total size and the piece length is not an exact multiple of the alignment, the result is provider.upload.piece_rule with detail `misaligned`.
6. Every other case is accepted, including a final piece shorter than the alignment whose end equals the total size.

The error carries the alignment, total size, offset, piece length, and detail token. A zero-length object is not sent as a piece; it is finished with no send (section 4.7).

### 6.2 Confirmed offset

`confirmed_offset_accepted` applies these checks in order.

1. Alignment of 0 returns provider.capabilities.alignment.
2. An offset greater than the total size returns provider.upload.confirmed_offset with detail `past_end`.
3. An offset equal to the total size is accepted, including zero equals zero.
4. An offset smaller than the total size is accepted only when it is an exact multiple of the alignment. Any other offset returns provider.upload.confirmed_offset with detail `unaligned`.

### 6.3 Download plan

`download_plan` applies these checks in order.

1. A range is present and capabilities say range reads are unsupported: provider.download.range_unsupported.
2. A range is present and its maximum length is 0: provider.download.range_empty.
3. No range: the plan is a window starting at 0 whose maximum length is the object size.
4. A range whose start is at or beyond the object size: the plan is empty.
5. Otherwise the plan is a window at that start with the requested maximum length.

`open_download` uses this plan and does not open a body when the plan is rejected. The body delivers the window described in section 4.8. A start past the end is a successful empty body, not provider.download.not_found. An absent object is provider.download.not_found before planning.

### 6.4 Sort key and earliest objects

The sort key, from most significant to least, is:

1. Creation time, compared by specs/unifs-types.md 4.3 `compare_provider_timestamps` (parsed millisecond when both parse, otherwise the original strings).
2. Object name, as raw bytes, shorter-or-equal prefix first.
3. Provider object id, compared as its raw bytes in byte order. The comparison does not decode those bytes and does not replace an undecodable sequence with an empty string. Valid ids are UTF-8, so the byte order is the UTF-8 byte order.

`earliest_objects` keeps every input whose creation time compares equal to the earliest creation time in the input, then orders that subsequence by name and then by provider object id. It does not drop ties. An empty input yields an empty subsequence.

The location winner is the first value of that ordered subsequence. Sync's revision tie-break is the random suffix on the object name and stays in `unifs-sync` (technical-spec.md 11.1). This helper does not apply that suffix rule.

`validate_find_result` requires the whole sequence to be strictly increasing in the full sort key.

### 6.5 Ensure location

The implementation has one stable root name and one stable name per location kind. Ensure location does the following for the root, then again for the requested kind under the chosen root:

1. List the children that have that name.
2. When the list is non-empty, the location winner is the folder to use. No folder is created.
3. When the list is empty, create one folder of that name, list again, and use the location winner of the second list. The second list covers a folder created by another device at the same time.
4. Losing duplicates are left in place.

The call returns the kind folder's provider object id. A later call, with the same remote folders still present, returns the same id. The provider does not record the id in the vault; the core may store it in account provider references (specs/unifs-types.md 5.5).

### 6.6 Upload session lifecycle

1. Begin yields offset 0 and a token. The object is not visible to stat, find, or list.
2. The caller persists the token outside this crate (technical-spec.md 10.2).
3. Send is legal only at the current confirmed offset. Any other offset returns provider.upload.offset_mismatch and sends nothing. The error carries both offsets.
4. On success, the confirmed offset increases by exactly the piece length, and the durable bytes are that piece.
5. On an error other than provider.upload.offset_mismatch and other than provider.upload.piece_rule, a following confirmed-offset read returns a count greater than or equal to the offset at the start of the failed call, and less than or equal to that offset plus the piece length. It never moves backward and never counts bytes the caller did not supply. The caller reads the confirmed offset before sending again.
6. Finish is legal only when the confirmed offset equals the total size. It then returns object information and the session no longer accepts send or finish.
7. Abandoning a session without finish does not produce a listed object. Cleanup of a finished object is `delete_object` on the returned id. Session expiry is reported as provider.upload.session_missing so the caller starts a new begin (technical-spec.md 6.3). This crate does not define the expiry duration.
8. Overlapping send or finish on one session cannot be expressed through the typed surface: send takes exclusive mutable access and finish consumes the session. The catalog has no code for that overlap.

When a refresh response carries a rotated refresh token, the provider reports the newly encoded credential blob through the optional `CredentialUpdate` sink supplied to `restore_with_credential_update`; the sink returns a result and the core re-saves the blob in the credential store. A failed re-save fails the refresh with `provider.transient` and the previous refresh token stays in memory, so the account is not used with an unpersisted rotation. Access material is otherwise refreshed in memory. When the stored blob can no longer authorize the account, the operation returns provider.auth.expired and the user authorizes again (technical-spec.md 6.1, 10.4).

### 6.7 Cancellation

Authorize observes the host's cancel flag. Send piece, read chunk, and list observe the flag passed into that call. The flag type is the same.

When the flag is already set at the start of the call, the call returns before any network and before any durable change. Authorize, send, read, and list all return provider.cancelled. Authorize returns no connected account.

When the flag becomes set during a call:

- Authorize returns provider.cancelled if it has not yet produced a connected account, and wipes any intermediate secret.
- Send returns provider.cancelled only when the piece was not accepted. A piece that was accepted is a success and advances the offset.
- Read returns provider.cancelled and an empty addition. Earlier chunks remain with the caller.
- List returns provider.cancelled and no page.

Finish, resume, stat, find, ensure, delete, revoke, capabilities, account info, begin, and open do not take a cancel flag.

### 6.8 Quota mapping

`quota_vault_fields` returns the pair stored on an account record (specs/unifs-types.md 5.5):

| Quota state | Total field | Used field |
| --- | --- | --- |
| Finite | The finite total | The used bytes |
| Unlimited | Absent | The used bytes |
| Unknown, with used bytes | Absent | Those used bytes |
| Unknown, without used bytes | Absent | Absent |

Unlimited and unknown are different in memory and the same in the vault record: the total is absent. Placement reads a fresh account-info value, not the collapsed vault field (blueprint.md 1.3; user Q1 C). This function does not treat an absent total as infinite.

### 6.9 Concurrency

`ProviderFactory`, `StorageProvider`, `AuthHost`, and `CancelFlag` are safe to share. An upload session and a download body are `Send`. An upload session is exclusively borrowed by send and consumed by finish; a download body is exclusively borrowed by read. Pure values in section 5 are immutable. Confirmed offset is the session's only changing observable, and it changes only by the rules in section 6.6.

### 6.10 Freshness and visibility

Stat, find, list, account info, and ensure observe remote state at the time of the call. An object appears in those reads only after finish has succeeded for it. Delete then makes it absent. A missing object on delete is an error at this boundary (section 4.6); the storage step that treats it as done is specified in technical-spec.md 10.6.

Open fixes the size used by that body. A later remote change does not enlarge the body. A body that cannot deliver the planned bytes returns provider.download.short.

### 6.11 Crash points

This crate has no journal. The crash contract for implementors is: the token plus a later confirmed-offset read are enough to resume a session that still exists, and resume never reports an offset beyond the bytes that were durable before the crash (technical-spec.md 4.1, 10.2). Journal states live in `unifs-storage` and `unifs-db`.

### 6.12 Clock and randomness

Authorize reads time only through the host clock. Later provider operations read time only through the factory clock. Neither path reads the operating-system clock. Random bytes come only from the factory `Rng` (technical-spec.md 4.1). Provider creation times returned inside object information are the provider's own timestamps, not this clock (technical-spec.md 11.1).

---

## 7. Errors

### 7.1 Error type

One `thiserror` enum belongs to this crate (technical-spec.md 4.3). That enum is private. The public error is a single value callers build only through the named constructors. The context inside each variant, and the functions that fill that context, are not public. Callers can read the stable code, the detail token, and the numeric fields. Context may include lengths, offsets, sizes, alignment, page size, and a retry-after in milliseconds. It never includes a location kind, credential bytes, token bytes, URLs, display identifiers, object bytes, provider response text, or a free-form string.

| Error | Detail token | Numeric context |
| --- | --- | --- |
| provider.upload.piece_rule | `empty_piece`, `overflow`, `past_end`, or `misaligned` | Alignment, total size, offset, piece length |
| provider.upload.confirmed_offset | `past_end` or `unaligned` | Alignment, total size, offset |
| provider.upload.offset_mismatch | `offset_mismatch` | Confirmed offset and supplied offset |
| provider.upload.incomplete | `incomplete` | Confirmed offset and total size |
| provider.credentials.empty, provider.credentials.too_long, provider.upload_token.empty, provider.upload_token.too_long, provider.list.page_token.too_long | `length` | Actual length and the allowed maximum |
| provider.list.page_size | `page_size` | Supplied page size |
| provider.download.chunk_size | `chunk_size` | Supplied maximum |
| provider.download.range_empty | `range_empty` | Start offset |
| provider.rate_limited, provider.quota_exceeded, provider.daily_limit | `retry_after` when a duration is present, otherwise `none` | Optional retry-after milliseconds |
| Every other code in section 7.2 | The same words as the code's last segment | None |

`Debug` and `Display` of an error show the stable code, the detail token, and the numeric context only.

### 7.2 Kind mapping

The catalog is closed. `error_kind_of` returns the kind in this table and no other. This crate never produces `Conflict`.

| Code | Kind |
| --- | --- |
| provider.credentials.empty | Integrity |
| provider.credentials.too_long | Integrity |
| provider.upload_token.empty | Integrity |
| provider.upload_token.too_long | Integrity |
| provider.object_name.invalid | Integrity |
| provider.mime_type.invalid | Integrity |
| provider.display_identifier.invalid | Integrity |
| provider.object_id.invalid | Integrity |
| provider.object_info.timestamp | Integrity |
| provider.checksum.invalid | Integrity |
| provider.list.page_token.too_long | Integrity |
| provider.download.short | Integrity |
| provider.credentials.rejected | AuthExpired |
| provider.auth.expired | AuthExpired |
| provider.authorize.browser_failed | UserActionRequired |
| provider.cancelled | UserActionRequired |
| provider.rate_limited | RateLimited |
| provider.quota_exceeded | QuotaExceeded |
| provider.daily_limit | QuotaExceeded |
| provider.upload.session_missing | NotFound |
| provider.stat.not_found | NotFound |
| provider.delete.not_found | NotFound |
| provider.download.not_found | NotFound |
| provider.location.not_found | NotFound |
| provider.transient | Transient |
| provider.capabilities.alignment | Bug |
| provider.list.page_size | Bug |
| provider.list.page_too_large | Bug |
| provider.list.duplicate_id | Bug |
| provider.upload.piece_rule | Bug |
| provider.upload.confirmed_offset | Bug |
| provider.upload.offset_mismatch | Bug |
| provider.upload.incomplete | Bug |
| provider.download.range_unsupported | Bug |
| provider.download.range_empty | Bug |
| provider.download.chunk_size | Bug |
| provider.find.unsorted | Bug |
| provider.find.duplicate_id | Bug |
| provider.authorize.url_invalid | Bug |
| provider.internal | Bug |

Caller mistakes and broken implementation invariants use `Bug`. Untrusted bytes and remote metadata that fail a bound use `Integrity`. A user abort or a browser that will not open uses `UserActionRequired`, so support's retry rule does not repeat the call (specs/unifs-support.md 6.2). `NotFound` is likewise not retried; a missing upload session means the caller begins a new upload (technical-spec.md 6.3, 10.4).

Optional retry-after is transported only. This crate does not turn it into a wait. `unifs-support` does that from the kind and the duration (specs/unifs-support.md 6.2).

### 7.3 Bus boundary

This crate does not assemble the three-field bus envelope. `unifs-protocol` maps code and kind and builds context without secrets or provider text (technical-spec.md 4.3).

---

## 8. Configuration

| Concern | Owner | Detail |
| --- | --- | --- |
| Piece alignment, checksum algorithm, range reads | This crate's capabilities value, filled in by the implementation | Not a `config.toml` key (specs/unifs-support.md 8) |
| Transport piece size and concurrency | `unifs-support` `AppConfig`; `unifs-storage` rounds pieces with `piece_accepted` | technical-spec.md 4.5, 10.2 |
| Page size and chunk maximum | The caller of list and read, inside section 5.1 | No hidden default on the trait operation |
| Managed folder names | The concrete provider, stable for stored data | specs/unifs-types.md 8 |
| OAuth client, endpoints, scopes | The concrete provider | technical-spec.md 6.2, 6.3 |
| When revoke runs on disconnect | `unifs-app` | The operation itself only removes remote authorization (technical-spec.md 12.1) |

This crate reads no `AppConfig` key.

---

## 9. Security and privacy

| Rule | Detail |
| --- | --- |
| Opaque secrets | Credentials and upload tokens are wiped on drop, redacted in `Debug`, and never placed in errors or log events (technical-spec.md 4.4, 7.7) |
| Authorization material | Codes, redirect URLs, and browser URLs are not returned, not stored in errors, and not logged. A rejected browser URL error carries no numeric context |
| File bytes | Piece and download bytes are not logged and are not copied into error values. Plaintext versus ciphertext is the caller's concern (blueprint.md 5.2) |
| Display identifier | Allowed on account info and redacted in `Debug`, consistent with specs/unifs-types.md 9 |
| Visible in `Debug` | Object names, provider object ids, sizes, quota numbers, capabilities, location kind, stable codes |
| Revoke | Does not delete remote objects (blueprint.md 21 item 16; technical-spec.md 12.1) |
| Logging | This crate emits no tracing events. Implementations that log follow technical-spec.md 4.4 |
| Retry text | Kinds and codes are the only provider outcome retry logic may read (technical-spec.md 4.3) |

The contract suite's log-capture test belongs to the flows that call a provider (technical-spec.md 4.4, 14). This crate's unit tests assert redaction on credentials, tokens, and errors directly.

---

## 10. External crates

| Crate | Role | Source |
| --- | --- | --- |
| thiserror | The error enum | technical-spec.md 3.3 |
| zeroize | Wipe credentials and upload tokens on drop | technical-spec.md 3.3 |
| proptest | Dev-dependency for the piece-rule properties | technical-spec.md 3.3 |

No `serde`, `tokio`, `reqwest`, `async-trait`, `secrecy`, `oauth2`, or HTTP crate is added. Trait futures use the standard library only. No other dependency without user approval (AGENTS.md).

---

## 11. Test plan

Ordered micro-features for TDD. Each begins with a failing test, verified for the right reason, and ends with fmt, clippy, nextest, and the dependency-rule check for this crate. Layers follow technical-spec.md 14. Behavioral upload, download, resume, and duplicate-folder cases are the testkit contract suite against the mock, not a second suite here (technical-spec.md 6.4, 17 phase 1).

| # | Name | Spec section | Layer | Key cases including edges and failures |
| --- | --- | --- | --- | --- |
| 1 | credentials_and_tokens | 4.1, 5.1, 5.6, 9 | unit | Credentials lengths 0, 1, 4096, 4097; token lengths 0, 1, 8192, 8193; `Debug` is `[redacted]`; after an explicit wipe the byte view is all zeroes |
| 2 | names_mime_and_url | 4.1, 5.1 | unit | Empty name; 255 of `a`; 256; slash; space; `.`, `_`, `-` accepted; MIME without a slash, with a space, with an empty side, 255 accepted; URL `https://` accepted; `http://127.0.0.1` and `http://localhost` accepted; `http://example` rejected; error omits the URL |
| 3 | capabilities_and_object_info | 4.1, 5.3, 5.4 | unit | Alignment 0 rejected; alignment 1 and 262144 accepted; checksum absent accepted; digest length 15 and 17 rejected; object id of 256 bytes accepted and 257 rejected; timestamp string of 65 rejected; field-order first failure |
| 4 | quota_mapping | 5.2, 6.8 | unit, known-answer | Finite with used below, equal to, and above total; unlimited; unknown with used; unknown without used; both non-finite states map to an absent total |
| 5 | piece_rule | 6.1 | unit, known-answer | Aligned non-final; short non-final; short final; exact-multiple final; empty piece; past end; overflow at the top of the 64-bit range; alignment 0 |
| 6 | piece_rule_properties | 6.1 | property | Every accepted non-final piece is a positive multiple of the alignment and ends before the total; every accepted final piece ends on the total; rejected pieces match a section 6.1 detail |
| 7 | confirmed_offset | 6.2 | unit | Zero; aligned middle; equal to total; unaligned; past end; zero-length object accepts offset 0 |
| 8 | earliest_and_find_order | 6.4, 4.1 | unit | Empty input; single winner; strict earlier creation time; tie kept and ordered by name then id; unparsed timestamps ordered by original string; unsorted find rejected; duplicate id rejected; equal names with distinct ids allowed |
| 9 | page_range_and_chunk | 4.1, 4.2, 6.3 | unit | Page size 0, 1, 1000, 1001; token 1024 and 1025; empty token means first page; page longer than requested rejected; range unsupported; maximum length 0; start equal to size is an empty plan; start past the end is empty; no range reads the whole object; chunk maximum 0 and 16777217 rejected; 1 and 16777216 accepted |
| 10 | error_catalog | 7 | unit, known-answer | Every section 7.2 code maps to exactly one kind; no code maps to Conflict; retry-after present, zero, and absent; `Debug` of each variant contains a sample secret, URL, and provider sentence in none of the rendered text |
| 11 | trait_surface | 4.4 through 4.8, 6.7 | unit | A stub factory, host, provider, session, and body compile as trait objects. The stub's authorize, send, read, and list observe a pre-set cancel flag and return the section 6.7 codes before a success value. Stat, delete, revoke, capabilities, account info, find, ensure, finish, resume, begin, and open succeed on the stub without a cancel argument. Restore of a 1-byte stub blob returns a provider and does not call the stub's network counter |

Coverage: 100% line coverage on validation, piece and offset rules, ordering, quota mapping, download planning, and error-kind mapping; at least 85% line coverage for the crate overall (technical-spec.md 14).

---

## 12. Fixtures

| Asset | Location | Purpose |
| --- | --- | --- |
| piece_rule.txt | crates/unifs-provider-api/tests/fixtures/ | One row per section 6.1 case: alignment, total, offset, piece length, accepted or detail token |
| quota_mapping.txt | crates/unifs-provider-api/tests/fixtures/ | One row per section 6.8 state and the two optional outputs |
| error_kinds.txt | crates/unifs-provider-api/tests/fixtures/ | Every section 7.2 code and its kind, in table order |
| find_order.txt | crates/unifs-provider-api/tests/fixtures/ | Small object-info rows and the expected earliest subsequence |

The in-crate stub from micro-feature 11 is test-only. The deterministic provider used by other crates is `unifs-provider-mock` (technical-spec.md 6.4). No binary golden file exists for this crate (section 5.8).

---

## 13. Done criteria

- Every operation in sections 4.1 through 4.8 is implemented and reachable from the library root or a documented public module.
- All 11 micro-features in section 11 were written red first, now pass, and followed the TDD cycle in AGENTS.md.
- Failing tests were never weakened, skipped, or deleted to obtain a green build.
- The contract suite is not claimed as done by this crate; it is done when `unifs-testkit` runs it against `unifs-provider-mock`.
- Workspace checks pass: cargo fmt, cargo clippy with warnings denied, cargo nextest, cargo deny, cargo audit, coverage at the section 11 floor, and the dependency-rules script.
- No `unwrap`, `expect`, or `panic` outside tests; no `unsafe`; no network, filesystem, or runtime type in the crate.
- Dependency manifest matches section 10 exactly.
- The spec stays consistent with blueprint.md, technical-spec.md, specs/unifs-types.md, and specs/unifs-support.md.

---

## 14. Decision log

| Topic | Decision | Source |
| --- | --- | --- |
| Crate responsibility | Factory, storage provider, auth host, sessions, pure shared checks | technical-spec.md 3.1, 6.1 |
| Workspace edges | Depends on types and support; concrete providers known only to app | technical-spec.md 3.1, 3.2 |
| Credentials opaque | Length-checked bytes; no parse in this crate; no rotation callback | technical-spec.md 6.1, 7.7 |
| Factory surface | Identify, authorize, restore. Clock and Rng live on the concrete factory | technical-spec.md 6.1; default, not overruled |
| Restore | Local validation only. Unreadable blobs are AuthExpired | default, not overruled |
| v1 provider id | Identify returns `gdrive`, including the mock | specs/unifs-types.md 5.2 |
| Location kinds | Data, Vault, Recovery live here. Implementations still serve every kind when asked | technical-spec.md 6.1; specs/unifs-types.md 1.2; default, not overruled |
| Ensure location | Create the root and the kind folder, relist, keep the earliest, do not delete losers | technical-spec.md 6.3, 16 item 15 |
| Calls take location ids | Ids come from ensure. Find returns every name match and does not drop losers | technical-spec.md 6.1; default, not overruled |
| Content type | Caller passes a MIME type. This crate checks the shape only | blueprint.md 7.2; default, not overruled |
| Object names | ASCII letters, digits, `.`, `_`, `-`, length 1 to 255, covering part names and structural vault names | default, not overruled |
| Capabilities | Alignment at least 1, algorithm `md5`, range-read flag. Drive's 262144 stays in gdrive | technical-spec.md 6.1, 6.3 |
| Quota states | Finite, unlimited, and unknown in memory | user Q1 C |
| Vault quota mapping | Finite total is stored. Unlimited and unknown both store an absent total. Used bytes are stored when known | user Q1 C; specs/unifs-types.md 5.5 |
| Piece rule | Shared pure check. Non-final pieces are exact multiples; the final piece may be short; empty pieces are rejected | technical-spec.md 6.1, 10.2; default, not overruled |
| Zero-length object | Begin then finish, with no send | default, not overruled |
| Session failure window | After a failed send, a new confirmed offset lies only inside the piece that was attempted | default, not overruled |
| Expired session | `NotFound` via provider.upload.session_missing, so retry does not replay it | technical-spec.md 6.3, 10.4; specs/unifs-support.md 6.2 |
| Missing delete | provider.delete.not_found. Storage treats that as success | technical-spec.md 10.6; default, not overruled |
| Download | Chunked reads, optional start and maximum length, empty success when the start is past the end, short body is Integrity | technical-spec.md 6.1, 10.3; default, not overruled |
| List | Caller-supplied page size 1 to 1000. Order is not significant. Find order is significant | default, not overruled |
| Cancellation | Same flag on authorize (through the host), send piece, download read, and list. Every abort returns provider.cancelled. Browser failure stays provider.authorize.browser_failed | technical-spec.md 6.1; user Q2 B |
| Browser URL | `https`, or `http` limited to loopback, length at most 4096, URL omitted from the error | default, not overruled |
| Browser URL error context | `provider.authorize.url_invalid` carries no numeric context; section 4.1 previously said "length only", which conflicted with section 7.1. Section 7.1 wins | user decision on spec conflict |
| Revoke | Idempotent remote authorization removal. Objects remain. App decides when disconnect calls it | technical-spec.md 6.1, 12.1 |
| Concurrency | Shared provider. Send borrows one session exclusively; finish consumes it; overlap is unrepresentable. Download read borrows one body exclusively | technical-spec.md 4.5 concurrency; user decision on §6.6/§6.9 conflict |
| Session overlap code | `provider.upload.session_busy` is not a catalog code. Exclusive send and a consuming finish already make that state unreachable, so the earlier choice to keep an unused stable code is dropped | user decision |
| Error context location | An error context does not carry a location kind. Context stays numeric, plus a retry-after when the rate or quota error has one | user decision |
| Closed error construction | An error is built only by its constructor. The context field and the functions that fill context are not public. Readers still see the code, the detail token, and the numeric fields | user decision |
| Find id order | The object id is ordered as raw bytes. The comparison does not decode the bytes and does not treat an undecodable id as empty | user decision |
| Loopback URL host | An http loopback address is accepted only when the host is exactly `localhost` or `127.0.0.1` and the next byte is the end, a slash, a colon, a question mark, or a hash. A name that only starts with that host is rejected | user decision |
| Async shape | Object-safe traits. Futures are standard-library trait objects. No tokio type | technical-spec.md 4.6; default, not overruled |
| Secret handling | `zeroize` on credentials and tokens. No `secrecy` dependency | technical-spec.md 3.3, 4.4; default, not overruled |
| Error catalog | Section 7.2 is closed. No provider response text. Retry-after is optional transport only | technical-spec.md 4.3; specs/unifs-support.md 6.2 |
| Tests | 11 micro-features for pure rules, catalog, and a trait stub. Contract suite stays in testkit | technical-spec.md 6.4, 14, 17 phase 1 |
| Caps chosen here | Credentials 4096, upload token 8192, page token 1024, page size 1000, chunk 16777216 | default, not overruled |
| Page token UTF-8 | The token is a text type; invalid UTF-8 cannot be constructed. Section 7.2 stays closed and only the 1 to 1024 byte length is validated | user decision on spec conflict |
| URL error context cleanup | Section 9 had a stale "length only" phrase; sections 4.1 and 7.1 and the earlier decision remain authoritative | user decision on spec conflict |
