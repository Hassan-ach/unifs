# unifs-testkit

Status: draft. Not approved.

Crate specification for the shared provider contract suite and the shared fake clock and RNG. Companion to technical-spec.md sections 3.1, 3.2, 4.1, 4.3, 4.4, 6.4, 14 and 17 phase 1. Implements no blueprint section by itself.

---

## 1. Purpose and boundaries

### 1.1 What this crate does

- Provides the one provider contract suite every `StorageProvider` must pass: upload, resume, download, range, stat, list, delete, creation-time reporting, and duplicate names (technical-spec.md 6.4, 14).
- Provides the shared fake clock and the shared fake RNG other crates' tests inject (technical-spec.md 3.1, 4.1; specs/unifs-support.md §1.2, §12).
- Runs that contract suite against `unifs-provider-mock` in this crate's own tests, which CI executes (technical-spec.md 6.4, 17 phase 1).

### 1.2 What this crate must never do

- Depend on `unifs-provider-gdrive`, open a browser, read the process environment, or contact a network (technical-spec.md 4.1, 6.4, 14). A live Drive run is the provider crate calling the suite with a provider it already connected.
- Enable `unifs-support`'s `test-util` feature by default, or be a normal dependency of any workspace crate (technical-spec.md 3.1, 4.1). The shared RNG is support's `test-util` type, and this crate's matching feature is off unless a test turns it on.
- Call mock fault methods, revoke, or any operation that is not on the provider traits (technical-spec.md 6.4; specs/unifs-provider-mock.md §4.4).
- Name journal operation kinds, vault states, folder names, OAuth endpoints, or HTTP status codes (technical-spec.md 6.2, 6.3, 9, 10).
- Read or write the filesystem, the credential store, or the operating-system clock or CSPRNG (technical-spec.md 4.1).
- Emit log events, or place credential bytes, upload-token bytes, download bytes, or URLs in a report or an error (technical-spec.md 4.4).
- Retry, sleep, spawn tasks, or name a runtime type (technical-spec.md 4.6, 10.4).
- Use `unsafe`, or `unwrap`, `expect`, or `panic` outside tests (technical-spec.md 4.1; AGENTS.md).

---

## 2. Place in the workspace

### 2.1 Dependencies

| Direction | Crate | What crosses the boundary |
| --- | --- | --- |
| Depends on | `unifs-types` | `Timestamp`, `ErrorKind`, `ProviderId` (technical-spec.md 3.1) |
| Depends on | `unifs-support` | `Clock` and `Rng` traits and their errors. This crate's `test-util` feature also turns on support's `test-util` feature (technical-spec.md 3.1, 4.1) |
| Depends on | `unifs-provider-api` | Traits, validators, cancel flag, and the closed provider catalog (technical-spec.md 6.1, 6.4) |
| Dev-depends on | `unifs-provider-mock` | CI builds two factories and runs the suite (technical-spec.md 6.4, 17 phase 1) |
| Depended on by | Test targets of later crates, as a dev-dependency only | Fake clock, fake RNG, and the contract suite |
| Must not depend on | `unifs-provider-gdrive`, `unifs-app`, `unifs-desktop`, `unifs-ui-*`, or any engine crate besides the three above | technical-spec.md 3.2; section 1.2 |

A normal (non-dev) dependency edge to `unifs-testkit` from any workspace package is a dependency-rule failure. The check in `scripts/check-dependency-rules.sh` gains this assertion next to the technical-spec.md 3.2 checks.

### 2.2 Parent document sections

| Section | Role in this spec |
| --- | --- |
| technical-spec.md 3.1, 3.2 | Crate row, dev-dependency only, injected ports |
| technical-spec.md 4.1, 4.3, 4.4 | Deterministic fakes, stable kinds, redaction |
| technical-spec.md 6.1, 6.4 | Trait behavior the suite asserts; one suite for mock and live Drive |
| technical-spec.md 14, 17 phase 1 | Contract layer; first tests are the suite against the mock. Crash injection waits for the `unifs-db` spec |
| specs/unifs-provider-api.md §4–§7 | Operations, ordering, cancellation, and the closed catalog |
| specs/unifs-provider-mock.md §4.1, §5.1 | CI factory inputs only; fault methods stay out of the suite |
| specs/unifs-support.md §4.1, §4.2, §12 | Clock trait and the shared manual clock. The shared RNG is support's `test-util` RNG |

Out of scope here: technical-spec.md 6.2 and 6.3 (OAuth and Drive HTTP), 7 (crypto formats), 8 (vault encoding), 9 (SQLite), and the journal state tables of sections 10 and 12. The crash-injection harness is added to this spec when the `unifs-db` spec is written.

---

## 3. Vocabulary

| Term | Meaning |
| --- | --- |
| Contract suite | The ordered cases in section 6.2. Every storage provider runs the same cases (technical-spec.md 6.4). |
| Contract input | The already connected provider, its factory, its credential bytes, a name prefix, and a list-page cap. The suite does not authorize. |
| Case | One named row of the suite. A failure is a report row. Later cases still run. |
| Report | The ordered pass or fail rows of one suite run. A report is a value, not an error. |
| Manual clock | The shared `Clock`. Reading it does not move it. Clones share one instant. |
| Fixed RNG | Support's `test-util` fixed-seed `Rng`, available from this crate only when this crate's `test-util` feature is on. Exclusive to one caller. |
| Failing RNG | Support's `test-util` `Rng` that refuses every non-empty fill, under the same feature. |

Terms defined in specs/unifs-provider-api.md §3 and specs/unifs-support.md §3 keep those meanings here.

---

## 4. Public contract

Library operations are synchronous except the contract suite, which is asynchronous and names no runtime type. Errors in this section are `testkit::Error` unless the row says the error is a support error. Reports are returned on success, including when every case failed.

### 4.1 Manual clock

The value implements `Clock`, is safe to share, and is cloneable. Clones read and move the same instant.

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| build_manual_clock | Unix millisecond count | Clock | — | Section 6.1. The instant is the input | support.clock.invalid_timestamp | None |
| clock_set | Clock, Unix millisecond count | Success | A clock from build_manual_clock | The instant becomes the input when that input is in range | support.clock.invalid_timestamp | Shared instant updated, or left unchanged on error |
| clock_advance | Clock, millisecond delta | Success | A clock from build_manual_clock | Section 6.1 | support.clock.invalid_timestamp | Shared instant updated, or left unchanged on error |
| clock_now | Clock | `Timestamp` | A clock from build_manual_clock | The current instant, still inside the timestamp bounds | — | None. Does not advance |

`clock_now` is the `Clock` trait operation. The other three are concrete operations. The delta is a signed 64-bit count and may be zero or negative.

### 4.2 Fixed RNG and failing RNG

These operations exist only when this crate's `test-util` feature is on. That feature is off by default. They return support's `test-util` fixed-seed RNG and failing RNG. This crate does not define a second generator. Neither value is shared across threads. A second sequence is a second build with the same seed.

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| build_fixed_rng | 64-bit seed | Support's fixed-seed RNG | Feature `test-util` is on | State is the seed before any step | — | None |
| fill_bytes | Destination length | Bytes written | Exclusive access | Section 5.2. A length of 0 writes nothing and does not step | — | Advances that RNG |
| next_u64 | — | 64-bit value | Exclusive access | The next eight bytes of fill_bytes, big-endian | — | Same as an eight-byte fill |
| build_failing_rng | — | Support's failing RNG | Feature `test-util` is on | Section 6.1 | — | None |
| failing fill_bytes | Destination length | No bytes written | Exclusive access | Length 0 succeeds. Any longer length leaves the destination unchanged | support.rng.entropy_unavailable | None |
| failing next_u64 | — | — | Exclusive access | — | support.rng.entropy_unavailable | None |

### 4.3 Provider contract suite

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| run_provider_contract | Contract input from section 5.3 | Report of the 26 cases in section 6.2, in that order | Prefix and page cap pass section 5.3 | Section 6.2. Each case runs, or is `skipped_dependency` when a required earlier case did not pass | testkit.input.invalid | Asynchronous. Calls the provider. Creates objects, then cleanup deletes the finished file ids it created. Does not delete location folders, does not revoke, and does not authorize |

The operation awaits each provider future. It does not poll on a timer. A provider future that is not ready leaves this operation not ready. `poll_once` is how this crate's CI drives the mock.

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| poll_once | One future | The future's output | — | If the first poll is ready, that output. A second poll never happens | testkit.contract.pending | Polls at most once |

---

## 5. Data and formats

This crate owns no vault, credential, or on-disk format. The tables in this section are the known answers. Fixture files in section 12 repeat them and do not add rows.

### 5.1 Clock instant

An accepted instant is a Unix millisecond count that `unifs-support` accepts for a `Timestamp` (specs/unifs-types.md 5.3; specs/unifs-support.md §4.1). The clock stores only accepted instants. The addition of a delta uses 64-bit wrapping rules only to detect overflow: an addition that wraps, and an addition whose sum is outside the accepted instants, are both rejected.

### 5.2 Fixed RNG sequence

This crate defines no step and no constants. The bytes are whatever support's `test-util` fixed-seed RNG produces (specs/unifs-support.md §4.2). The known answers are the lines of `crates/unifs-support/tests/fixtures/fixed_seed.txt`: seed 2864434397110627411, 16 bytes `d410c1dca67af6db68454c714b52b47d`, then the 64-bit values 15280926689098135259 and 7513495602816267389.

A fill that needs only part of a word still consumes that word. For that same seed, a one-byte fill yields `d4`, and the next eight-byte fill yields `68454c714b52b47d`.

### 5.3 Contract input and names

| Field | Rule |
| --- | --- |
| Factory | The factory that authorized the provider |
| Provider | A connected storage provider. Authorization has already succeeded |
| Credentials | The credential bytes passed to restore. The suite does not check their length |
| Prefix | 1 to 16 bytes, each an ASCII letter, digit, `.`, `_`, or `-` |
| Page cap | Integer from 1 to 10000. The standard input uses 1000 |

Object names are the prefix, a hyphen, and a suffix from the table below. MIME type for every upload is `application/octet-stream`. Payloads:

| Use | Bytes |
| --- | --- |
| Empty | No bytes. MD5 `d41d8cd98f00b204e9800998ecf8427e` |
| Short | `abc` (bytes 0x61, 0x62, 0x63). MD5 `900150983cd24fb0d6963f7d28e17f72` |
| Resume | Length is the reported alignment plus 1. Byte at index `i` is the remainder of `i` divided by 251 |
| One-byte objects | The single byte named in section 6.2 |
| Bad-offset object | Length is twice the reported alignment. The suite does not finish it |

| Suffix | Object |
| --- | --- |
| `empty` | Zero-byte upload |
| `short` | `abc` |
| `hidden` | Started and not finished |
| `resume` | Two-piece upload |
| `badoff` | Wrong-offset send |
| `early` | Finish before any byte, then completed |
| `dup` | Two finished objects with this same name |
| `cancel` | Send with the cancel flag already set |

Missing-object id text is `missing-object`. Missing-location id text is `missing-location`. Neither is an id the suite received from the provider.

A report row has the case name, outcome `passed` or `failed`, a detail token from section 6.2, and expected and actual tokens. Expected and actual are `ok`, a stable provider code, `equal`, or `differ`. They are never raw bytes, credential text, or token text.

### 5.4 Versioning

No format version. Case names are fixed for v1. A new case is added only by a spec change that appends a catalog row. The RNG sequence is support's.

---

## 6. Behavior

### 6.1 Clock and RNG

`build_manual_clock` rejects an out-of-range count and returns no clock. `clock_set` and `clock_advance` leave the previous instant in place when they reject. `clock_advance` by zero succeeds. Two clones observe one instant: an advance through either clone is the value `clock_now` returns on the other. Overlapping advances on clones all land: no advance is lost between a read and a write.

`clock_now` does not move the instant. Equal instants across two reads are allowed (specs/unifs-support.md §4.1). Support's stepped clock is not this clock: that value is not shared across clones, and this crate's `now` does not advance.

A fixed-RNG fill of length 0 does not change the state. A fill that needs one byte consumes a whole word, as section 5.2 states. `next_u64` is an eight-byte fill interpreted big-endian (specs/unifs-support.md §4.2). The failing RNG's zero-length fill succeeds and does not report entropy failure. With the `test-util` feature off, the fixed RNG and the failing RNG are absent.

### 6.2 Contract cases

The suite checks the prefix and the page cap first. A rejected input returns `testkit.input.invalid` and makes no provider call.

It then runs the cases below in order. A case whose required earlier case did not pass fails with detail `skipped_dependency` and makes no provider call. Every other case still runs. The requirements are: cases 8 through 13 and 18 through 25 need case 5; case 11 also needs case 4; cases 11, 12, and 15 also need case 2; cases 14, 15, and 24 need case 9; case 21 needs case 18; case 22 needs case 21. Case 26 always runs and deletes only ids this run finished and has not already deleted. Provider calls go through the trait on the supplied provider, except `identify` and `restore`, which use the factory. The suite compares checksums with MD5 of the bytes it sent. Empty and short checksums must also equal section 5.3.

Object information is accepted only when `validate_object_info` accepts it. Find results must pass `validate_find_result`. List pages must pass `validate_list_page`. Those validator failures fail the case with detail `code`.

The suite reads each planned object whole with a bound of the payload length it sent plus one chunk. A provider that keeps returning bytes stops the read there, and the overlong bytes fail the case's `bytes` comparison; the read never grows without bound.

Creation-time reporting, for every finished object the suite stats immediately after finish: the creation-time string and the modification-time string equal the strings on the finish result, the name equals the requested name, and the size equals the payload length.

| # | Case | Required result | Failure detail |
| --- | --- | --- | --- |
| 1 | identify | Factory identity is `gdrive` | `code` |
| 2 | capabilities | Section 6.2.1. Read-only | `code` or `capabilities` |
| 3 | account_info | Section 6.2.1. Read-only. Display identifier passes the provider-api check | `code`, `display`, or `quota` |
| 4 | restore | Restore of the supplied credentials succeeds. That provider's display identifier equals case 3, and its quota passes the same shape check | `code`, `display`, or `quota` |
| 5 | ensure_data | Two ensures of Data return one id | `code` or `id` |
| 6 | ensure_vault | Two ensures of Vault return one id, different from Data | `code` or `id` |
| 7 | ensure_recovery | Two ensures of Recovery return one id, different from Data and Vault | `code` or `id` |
| 8 | upload_empty | Find of `empty` is empty before finish. Finish with no send succeeds. Stat matches. Checksum is the empty digest | `code`, `hidden`, `checksum`, `name`, `size`, `time` |
| 9 | upload_short | One piece of `abc` at offset 0, then finish. Stat matches. Full read returns `abc`. Checksum is the `abc` digest | `code`, `bytes`, `checksum`, `name`, `size`, `time` |
| 10 | upload_hidden | Begin size 1, byte `h` (0x68). Do not finish. Find of `hidden` is empty | `code`, `hidden` |
| 11 | resume_partial | Section 6.2.2 | `code`, `checksum`, `bytes`, `size` |
| 12 | resume_bad_offset | Section 6.2.2 | `code`, `context` |
| 13 | finish_incomplete | Begin size 1. Finish before send returns `provider.upload.incomplete` with confirmed offset 0 and total 1, and the session stays open. Send byte `f` (0x66) and finish succeeds | `code`, `context` |
| 14 | download_full | A new full read of the short object returns `abc` | `code`, `bytes` |
| 15 | download_range | Section 6.2.3 | `code`, `bytes` |
| 16 | download_missing | Open of `missing-object` returns `provider.download.not_found` | `code` |
| 17 | stat_missing | Stat of `missing-object` returns `provider.stat.not_found` | `code` |
| 18 | find_duplicates | Section 6.2.4 | `code`, `count`, `order` |
| 19 | list_pages | Section 6.2.4 | `code`, `missing_id`, `page_cap` |
| 20 | list_missing_location | List of `missing-location` with page size 1 and no token returns `provider.location.not_found` | `code` |
| 21 | delete_one | Delete the first duplicate id. Find of `dup` returns only the other id. Stat of the deleted id is `provider.stat.not_found`. A full read of the survivor returns its byte | `code`, `count`, `bytes` |
| 22 | delete_missing | Delete of that same id returns `provider.delete.not_found` | `code` |
| 23 | cancel_send | Section 6.2.5 | `code`, `hidden` |
| 24 | cancel_read | Section 6.2.5 | `code`, `bytes` |
| 25 | cancel_list | Section 6.2.5 | `code` |
| 26 | cleanup | Section 6.2.6 | `cleanup` |

A passed row has detail `ok`, expected `ok`, and actual `ok`. A `code` failure carries the expected code or `ok`, and the actual provider code. A `bytes`, `checksum`, `name`, `size`, `time`, `id`, `count`, `order`, `capabilities`, or `quota` failure carries expected `equal` and actual `differ`. A call that succeeds but reports a wrong value carries expected `equal` and actual `differ` as well; in case 1 the expected token is the `gdrive` identifier code (user decision).

#### 6.2.1 Capabilities and quota

Capabilities is one read. `validate_capabilities` accepts the value. The alignment is at least 1. The checksum algorithm is `md5`. The range-read flag is the flag later cases obey. The call changes no remote state.

Account info is one read on the supplied provider, and restore repeats it on the restored provider. The display identifier passes the provider-api check. The quota is one of the three shapes in specs/unifs-provider-api.md §5.2: finite, with both a total and a used count; unlimited, with a used count and no total; or unknown, with no total and a used count either present or absent. The suite does not require a particular shape, and it does not compare the counts with a fixed number. The call changes no remote state.

#### 6.2.2 Resume and a rejected offset

Resume payload and length are section 5.3. The first send is at offset 0 with length equal to the alignment from case 2. That length is a non-final piece. The confirmed offset becomes the alignment. `resume_upload` of the token on the original provider returns that offset. `resume_upload` of the same token on the provider from case 4 returns that offset. The second send is the last byte at that offset. Finish succeeds, stat size equals the payload length, the checksum equals MD5 of the payload, and a full read returns the payload.

The bad-offset upload has length twice the alignment from case 2. Before any successful send, the suite sends a piece at offset equal to the alignment and length equal to the alignment. That piece is a legal final piece at the wrong offset. The call returns `provider.upload.offset_mismatch` with confirmed offset 0 and supplied offset equal to the alignment. A following confirmed-offset read returns 0. The suite does not finish this session. Find of `badoff` stays empty.

The suite builds its fixtures from the reported alignment. An alignment whose payload length or whose twice is not representable, or that is larger than one download chunk (16 MiB), cannot build these objects: cases 11 and 12 fail with detail `code` and the actual `provider.capabilities.alignment` code (user decision).

#### 6.2.3 Range

When capabilities say range reads are supported, open of the short object at start 1 and maximum 1 returns one body whose read is the byte `b`. Open at start 3 and maximum 1, and open at start 4 and maximum 1, each return a body whose read is empty and successful. When range reads are not supported, open at start 1 and maximum 1 returns `provider.download.range_unsupported`, and a full read of the short object still returns `abc`.

#### 6.2.4 Duplicate names and list

The suite finishes two objects named `dup`, payloads `d` (0x64) and `e` (0x65), each a one-byte piece. Find of `dup` returns exactly those two infos, and `validate_find_result` accepts them. The suite does not require the two creation times to differ.

List of the Data id uses page size 1 and starts with an absent token. It follows next-page tokens until one is absent, and it stops after the page cap even if a token remains. Stopping at the cap fails the case with detail `page_cap` when a finished id from this run was not seen. The walk's ids are unique. Every id the suite has finished so far is in the walk. Extra ids are allowed. The unfinished names `hidden` and `badoff` are absent from find. List order is not compared (specs/unifs-provider-api.md §6.4).

Finished ids at this case are `empty`, `short`, `resume`, `early`, and both `dup` objects.

#### 6.2.5 Cancel

The cancel flag is set before the call and is the flag from specs/unifs-provider-api.md §4.4.

Cancel send begins `{prefix}-cancel` at size 1, then send of one byte `x` (0x78) at offset 0 with the flag set. The result is `provider.cancelled`. Resume of that token reports confirmed offset 0. Find of `cancel` is empty.

Cancel read opens a new full body of the short object and reads with the flag set. The result is `provider.cancelled`. A later open without the flag still returns `abc`.

Cancel list requests page size 1 of the Data id with the flag set. The result is `provider.cancelled` and no page. A later list without the flag returns a page.

#### 6.2.6 Cleanup

Cleanup deletes every finished file id this run still owns. It does not delete the id already removed by `delete_one`, and it does not delete location ids or the unfinished sessions. Each of those deletes succeeds. A following find of each suite name returns an empty sequence. `provider.delete.not_found` during cleanup is a failure with detail `cleanup`.

### 6.3 Concurrency

The manual clock is safe to share. RNG values require exclusive access. One suite call uses its provider sequentially and does not overlap sessions.

---

## 7. Errors

### 7.1 Error type

One `thiserror` enum belongs to this crate (technical-spec.md 4.3). Contract mismatches are report rows, not errors. Clock and RNG failures use the support errors (specs/unifs-support.md §7.2).

| Code | Detail | Context | Kind |
| --- | --- | --- | --- |
| testkit.input.invalid | `prefix` or `page_cap` | Page cap includes the rejected number. Prefix context is only the detail token | Bug |
| testkit.contract.pending | `pending` | None | Bug |

`Debug` and `Display` show the stable code, the detail token, and the numeric context only.

### 7.2 Kind mapping

`kind_of` returns `Bug` for every code in section 7.1. The crate produces no other kind.

### 7.3 Bus boundary

This crate does not assemble the bus envelope. Its errors never leave the test process (technical-spec.md 4.3).

---

## 8. Configuration

| Parameter | Value | Allowed range | Owner |
| --- | --- | --- | --- |
| Name prefix | Caller input. CI uses `t` | Section 5.3 | The suite caller |
| List page cap | Caller input. The standard input uses 1000 | 1 to 10000 | The suite caller |
| Mock alignment and range flag | CI only, section 11 | The mock constructor's rules | This crate's tests, not the library |
| Clock start and RNG seed | Caller input | Section 5.1 and any 64-bit seed | The suite caller |

No `config.toml` key is read. The suite takes piece sizes from the provider's reported alignment (technical-spec.md 6.1).

---

## 9. Security and privacy

| Rule | Detail |
| --- | --- |
| Credentials | Passed through to restore. Dropped with the provider-api type, which wipes them. Never copied into a report, an error, or a log line |
| Tokens and download bytes | Not stored in reports or errors |
| Fixed RNG | This crate adds no `Debug` for the seed. The value is support's type, and the seed is not logged |
| Manual clock | `Debug` may show the millisecond count. That count is not a secret |
| Contract input | `Debug` shows the prefix and the page cap. Credentials render as `[redacted]` |
| Live accounts | This crate never reads credentials from the environment and never revokes. Cleanup deletes only finished file ids this run created |
| Logging | The library emits no tracing events |

The secret-log test of the main flows stays with those flows (technical-spec.md 4.4; specs/unifs-provider-api.md §9).

---

## 10. External crates

| Crate | Role | Source |
| --- | --- | --- |
| thiserror | The error enum | technical-spec.md 3.3 |
| md-5 | Checksum of the bytes the suite sent, compared with the provider digest | technical-spec.md 3.3 |

No `tokio`, `proptest`, `wiremock`, `rand`, `getrandom`, `tracing`, or `serde` dependency is added. No other dependency without user approval (AGENTS.md).

---

## 11. Test plan

Ordered micro-features for TDD. Each begins with a failing test, verified for the right reason, and ends with fmt, clippy, nextest, and the dependency-rule check. An item uses only behavior covered by earlier items. Layers follow technical-spec.md 14.

The CI host given to the mock records `open_url` and fails that test if it is called. The mock factory's clock and the host clock are one manual clock. The suite input uses prefix `t` and page cap 1000.

| # | Name | Spec section | Layer | Key cases including edges and failures |
| --- | --- | --- | --- | --- |
| 1 | manual_clock | 4.1, 5.1, 6.1 | unit | Build at 0; now does not advance; set then now; advance by 0, by 1, and by a negative delta that stays in range; clone sees the advance; out-of-range build, set, and advance return support.clock.invalid_timestamp and leave a built clock unchanged |
| 2 | fixed_rng | 4.2, 5.2, 6.1 | unit, known-answer | With `test-util` on, the bytes match support's `fixed_seed.txt`, including the partial-word split in section 5.2; zero-length fill does not change the next word. With the feature off, the fixed RNG is absent |
| 3 | failing_rng | 4.2, 6.1 | unit | Under `test-util`, zero-length fill succeeds; a non-empty fill returns support.rng.entropy_unavailable and leaves the destination unchanged; `next_u64` returns the same error |
| 4 | poll_once | 4.3, 7.1 | unit | An immediately ready success is returned; a pending future returns testkit.contract.pending / Bug and is not polled again |
| 5 | contract_identity | 6.2 cases 1–4, 6.2.1 | contract | Mock identify is `gdrive`; capabilities pass `validate_capabilities` with alignment at least 1 and algorithm `md5`; account info and restore each return one of the three quota shapes and the same display identifier; empty credentials fail restore with detail `code` and actual `provider.credentials.empty` |
| 6 | contract_ensure | 6.2 cases 5–7 | contract | Each kind is stable across two calls; the three ids differ |
| 7 | contract_upload | 5.3, 6.2 cases 8–10 | contract, known-answer | Empty and `abc` digests match section 5.3; hidden name is absent from find; stat creation time equals finish |
| 8 | contract_resume | 6.2.2, cases 11–13 | contract | Partial resume on the original provider and on the restored provider; bad offset leaves confirmed offset 0; incomplete finish stays open and can then complete |
| 9 | contract_download | 6.2.3, cases 14–17 | contract | Full `abc`; range window and empty tails on the range-enabled factory; missing id codes |
| 10 | contract_duplicates_and_list | 6.2.4, cases 18–20 | contract | Two `dup` objects, find accepted by `validate_find_result`; page size 1 walk contains every finished id; missing location code; list order is not asserted |
| 11 | contract_delete | 6.2 cases 21–22 | contract | Survivor remains readable; second delete is `provider.delete.not_found` |
| 12 | contract_cancel | 6.2.5, cases 23–25 | contract | Pre-set flag on send, read, and list; send stores nothing; a later read still returns `abc` |
| 13 | contract_cleanup_and_redaction | 6.2.6, 7.1, 9 | contract, security | Cleanup removes finished names and not the location ids; `Debug` of the input and of `testkit.input.invalid` contain a sample credential string in none of the rendered text |
| 14 | contract_both_configs | 8, 11 | integration | The same suite passes on the Drive stand-in factory (alignment 262144, range reads on, default quota) and on alignment 1 with range reads off. The second run takes the `range_unsupported` branch. Both runs accept whichever quota shape the factory reports |
| 15 | dev_dependency_only | 2.1 | contract | The dependency script fails a normal edge from a workspace package to `unifs-testkit` and accepts this crate's dev edge to `unifs-provider-mock` |

Coverage: every catalog case is asserted; at least 85% line coverage for the crate (technical-spec.md 14).

---

## 12. Fixtures

| Asset | Location | Purpose |
| --- | --- | --- |
| checksum_vectors.txt | crates/unifs-testkit/tests/fixtures/ | Two lines, `empty 0 d41d8cd98f00b204e9800998ecf8427e` and `abc 3 900150983cd24fb0d6963f7d28e17f72` |

The library does not read these files. The checksum test reads `checksum_vectors.txt` and compares it to section 5.3. The RNG test reads `crates/unifs-support/tests/fixtures/fixed_seed.txt` and compares it to section 5.2. This crate has no second RNG vector file.

No binary golden file exists for this crate. Envelope, container, and vault goldens stay in `unifs-crypto` and `unifs-vault` (technical-spec.md 14).

---

## 13. Done criteria

- Every operation in section 4 is implemented and reachable from the library root.
- All 15 micro-features in section 11 were written red first, now pass, and followed the TDD cycle in AGENTS.md.
- Failing tests were never weakened, skipped, or deleted to obtain a green build.
- CI runs the contract suite against both mock configurations in micro-feature 14. This crate has no live Drive test and no credential environment variable.
- The dependency script rejects a normal dependency on this crate.
- Workspace checks pass: cargo fmt, cargo clippy with warnings denied, cargo nextest, cargo deny, cargo audit, coverage at the section 11 floor, and the dependency-rules script.
- No `unwrap`, `expect`, or `panic` outside tests; no `unsafe`; no network, filesystem, browser, or runtime type in the library.
- This crate's `test-util` feature is off by default. A workspace release build that does not turn that feature on leaves support's `test-util` feature off.
- Dependency manifest matches section 10, plus the workspace crates in section 2.1.
- The spec stays consistent with blueprint.md, technical-spec.md, specs/unifs-types.md, specs/unifs-support.md, specs/unifs-provider-api.md, and specs/unifs-provider-mock.md.

---

## 14. Decision log

| Topic | Decision | Source |
| --- | --- | --- |
| Crate responsibility | Contract suite, shared fakes, and fixtures for those. The crash harness is not in this draft | technical-spec.md 3.1, 6.4 |
| Workspace edges | Library depends on types, support, and provider-api. Mock is a dev-dependency. No gdrive dependency | technical-spec.md 3.1, 3.2; specs/unifs-provider-api.md §2.1; specs/unifs-provider-mock.md §2.1 |
| Dev-dependency only | A normal edge to this crate fails the dependency script | technical-spec.md 3.1 |
| Live Drive | The suite takes an already connected provider. The provider crate authorizes and calls it. This crate does not read credentials. It does not call revoke | technical-spec.md 6.4, 14; revoke excluded by user decision; the rest is a default |
| Suite shape | One trait-level catalog. It adapts to the reported alignment and range flag | technical-spec.md 6.4; specs/unifs-provider-api.md §5.3 |
| Duplicate folders | The suite checks that ensure is stable and that two finished files may share a name. Creating a losing folder is a mock fault and stays in `unifs-provider-mock` | technical-spec.md 6.4; specs/unifs-provider-api.md §6.5; default |
| List order | Not asserted. Find order is asserted through `validate_find_result` | specs/unifs-provider-api.md §6.4 |
| List membership | The walk must contain this run's finished ids. Extra ids are allowed so a used account can run the same suite | default |
| Creation times | Finish and the following stat report the same strings. The suite does not require two uploads to receive different times | technical-spec.md 6.4; default |
| Checksums | MD5 of the sent bytes, with empty and `abc` locked to section 5.3 | technical-spec.md 3.3, 6.3 |
| Capabilities and quota | Read-only. Capabilities must pass `validate_capabilities` with alignment at least 1 and algorithm `md5`. Account info and restore must each return one of the three quota shapes, with no required mode and no required counts. Revoke is not a suite case | user decision; specs/unifs-provider-api.md §5.2, §5.3 |
| Cancellation | Pre-set flag on send, read, and list only | specs/unifs-provider-api.md §6.7 |
| Cleanup | Deletes finished file ids from this run, not location folders | default |
| Fake RNG | Reuse support's `test-util` fixed-seed RNG and failing RNG. This crate's `test-util` feature is off by default and is what turns support's feature on. No second step | user decision; technical-spec.md 4.1; specs/unifs-support.md §4.2 |
| Fake clock | Shared clones, `now` does not advance, out-of-range updates are rejected and leave the instant. Support's stepped clock is a different value | specs/unifs-support.md §4.1; default |
| Crash harness | The crash-injection harness is added to this spec when the `unifs-db` spec is written | user decision |
| Reports versus errors | A finished suite returns a report. Errors are invalid input and a pending poll. Both are Bug | technical-spec.md 4.3; default |
| Runtime | Suite is asynchronous and names no runtime. CI uses `poll_once` because the mock is immediately ready | technical-spec.md 4.6; specs/unifs-provider-mock.md §4 |
| Fixtures | Text known answers only. Format goldens stay in crypto and vault | technical-spec.md 14; specs/unifs-support.md §5.3 |
| External crates | `thiserror` and `md-5` only | technical-spec.md 3.3 |
| Tests | 15 micro-features. CI runs both mock capability configurations | technical-spec.md 14, 17 phase 1 |
| Report tokens of a successful call | A call that succeeds but reports a wrong value carries expected `equal` and actual `differ`; case 1's expected token is the `gdrive` identifier code. No fabricated codes | user decision |
| Alignment ceiling | Cases 11 and 12 reject an alignment whose payload length or whose twice is not representable, or larger than one download chunk (16 MiB), with the `provider.capabilities.alignment` code. The suite never attempts an oversized fixture | user decision |
| Bounded read | The suite's full read stops after one chunk past the payload length it sent; overlong bytes fail the `bytes` comparison | review; default |
| Clock atomicity | `clock_advance` holds one guard across the read, the addition, and the write, so overlapping advances on clones never lose an update | review; spec §6.3 |
