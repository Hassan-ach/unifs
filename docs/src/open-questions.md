# Open questions

Things this book could not confirm from the code. Each entry names the file and line where the question arises. They are questions, not tasks: none of them changes the documented behavior.

```mermaid
flowchart LR
    CODE["Code shows a decision"] --> Q["Question: why this way?"]
    Q --> ANSWER["One or two sentence answer"]
    ANSWER --> PAGE["Linked concept page"]
    Q -.-> C1["Why questions"]
    Q -.-> C2["Inconsistencies"]
    Q -.-> C3["Unconfirmed behavior"]
    Q -.-> C4["Unused or unwired code"]
```

## Why questions

The code shows the decision; it does not show the reason. Answer in one or two sentences and the answer belongs in the linked concept page.

1. Why are there five recovery copies? `crates/crypto/src/journal.rs` fixes `RECOVERY_SET_SIZE = 5` and `crates/app/src/vault_create/` creates five. Is five a product rule or a distribution requirement?
2. Why does one worker thread execute every command? `crates/app/src/dispatch.rs` routes all commands through a single worker. Is serialization required for vault correctness, or is it a simplicity choice?
3. Why these compaction defaults: `max_records = 100`, `max_age = 7 days`, `keep_snapshots = 3`? They are in `crates/support/src/config/fields.rs`; the reason for the values is not recorded.
4. Why is the same 4096-byte cap used for a key blob body and for envelope ciphertext, when the AEAD tag reduces the usable body to 4080 bytes? `crates/crypto/src/keys.rs` and `crates/crypto/src/envelope.rs` disagree by 16 bytes.
5. Why does the dev local provider persist its state to disk? `crates/provider-local/src/persist/mod.rs` writes a state file. Was persistence needed to test restarts, or only to keep objects across launches?
6. Why are there no scheduled integrity checks? A file is verified when it is downloaded, but `crates/app/src/sync_flow.rs` does not scan stored parts.

## Inconsistencies

- `crates/vault/src/compaction.rs:114-131` ignores record names at or below the base snapshot in its gap check, while `:155-161` schedules all of them for deletion. Is such input expected, or a caller error?
- `crates/db/src/database/mod.rs:10-11` labels the local flavor `local-2` while `LOCAL_USER_VERSION` equals `SCHEMA_VERSION` (4). Does `local-2` track a separate revision or only a flavor?
- `crates/protocol/src/error.rs:248` classifies `QueryReplyClosed` as `Transient`; every other "closed" variant is `Bug`.
- `crates/app/src/error.rs:38,138` defines `app.database.unavailable`; `ui-nsh` maps it to an exact sentence. Engine codes still use the kind hint plus the code.
- `accounts.provider_references` is CBOR and validated, but every writer stores an empty map (`crates/app/src/accounts/connect.rs:189,218`, `crates/app/src/vault_rebind/common.rs:30`). Is it reserved for provider folder or file ids?
- `sync_state.remote_revision` and `meta.local_revision` are written separately (`crates/app/src/commit.rs:417`, `crates/db/src/apply/mod.rs:216`) and no code compares them. Should they always be equal?
- `StorageConfig::container_segment_size_bytes` is persisted and validated (`crates/types/src/config.rs:14,47-50`), but no app path reads it; upload, download and vault encoding use `AppConfig::container_segment_size`.
- If the rotation's `started` journal write fails after `RotationStarted` is applied, the vault stays open for rotation with no local journal. `resume_rotation` then returns `app.operation.not_found`, and a fresh attempt is rejected with `vault.replay.rotation_open`; no repair path was found (`crates/app/src/vault_rotation/rotate.rs:149-193`).
- `resume_password_change` ignores the persisted state string, re-runs from the newest envelope and does not unlock (`crates/app/src/builder/app.rs:39-57`); no production caller exists, and startup recovery skips key journals (`crates/app/src/recovery/mod.rs:79-84`).
- Role assignment at creation is index-based: `crates/app/src/vault_create/context.rs` gives `Backup` to the entry at `index == 1`. If the Master is not the first `ordered_pending` entry, no account receives the `Backup` role.
- After a recovery unlock, the backup pass is only queued: `publish_rebuilt` sets `backup_due` (`crates/app/src/vault_rebuild.rs:278`), the command deletes old envelopes on the Master account (`crates/app/src/vault_flow.rs:241`), and the mirror runs afterwards from `maintenance::run` (`crates/app/src/dispatch.rs:220`). Confirmation now prunes stale copies on Backup best-effort, but should the unlock delete from Backup directly instead of relying on the later mirror?

## Unconfirmed behavior

- Is the query context meant to stay stale after a non-mutating command? `crates/app/src/dispatch.rs:192,223` refreshes it only after mutations, while unlock commands are excluded from that class (`crates/app/src/ops.rs:278-287`). `QueryContext::session_state` can therefore still report `Locked` after a successful unlock (`crates/app/src/queries/source.rs:163-165`). The same gap applies to an inline `CancelOperation` and to replayed commands, so a query can briefly miss a flag set by a cancellation.
- Does the desktop host run `recover_interrupted`? `ui-nsh` never calls it, so on a desktop-only host abandoned storage journals and Master-move or recovery rows persist until `unifsd` starts.
- In the locked-repair reconnect path, `crates/app/src/accounts/connect.rs` sets `runtime.record.status = Active` on the existing runtime and then reinserts a `record` whose fields were not updated. Which status is meant to be durable?
- The Master move has no in-process resume; startup recovery abandons a pending move and marks its journal failed (`crates/app/src/master_move.rs`, `crates/app/src/recovery/mod.rs`). Is abandoning after the role swap always safe?
- `sync_task` now waits through the app sleep port, but that port wraps `tokio::time::sleep` (`crates/app/src/sleep.rs:4`) while `support::Clock` exposes only `now()` (`crates/support/src/clock.rs:5-7`). Should time-based waits be driven by an injected clock instead?
- Can an OS keyring accept a 4096-byte secret? `crates/credstore/src/keyring_store.rs:47` enforces the bound before the backend, and no test exercises a real keyring.
- Is `MESSAGE_CATALOG` meant to feed later UI text? `crates/protocol/src/catalog.rs:1` has no consumer outside its own test.
- Is the provider contract suite meant to cover the dev factory? `crates/testkit/src/contract/identity.rs:11` requires `ProviderId::Gdrive`, while the dev factory returns `ProviderId::Local` (`crates/provider-local/src/factory/mod.rs:155`).
- Are the OAuth response pages in the right place? `crates/oauth-kit/src/pages.rs:3` embeds fixtures from `tests/fixtures`.
- Are `GDriveConfig::consent_timeout_ms` and `cancel_poll_interval_ms` user-configurable? `crates/provider-gdrive/src/config.rs:43-45` defines them, but `config.toml.example` has no keys for them.
- Does `cargo nextest run -p testkit` build targets with `required-features = ["test-util"]`? `crates/testkit/Cargo.toml:29-36` marks them, but the behavior is Cargo's, not the repository's.
- Commit verification is driven by the newest snapshot's key version (`crates/app/src/commit.rs:241-258`); with no snapshot the observed head equals the published head, so the check always passes (`crates/sync/src/envelope.rs:87-94`). A rotation that published an envelope but no snapshot is not caught there.
- After a provider delete failure the files stay `Deleting` and the listing hides them (`crates/app/src/queries/mod.rs:108-116`), while the window shows only a banner and has no recovery entry point (`crates/app/src/builder/app.rs:29-37`); maintenance now retries pending deletes, but a file remains unreachable from the UI while every retry keeps failing.

## Unused or unwired code

- `crates/storage/src/journal/mod.rs:66` and the recovery helpers `reconcile_reservations`, `stale_reservations`, `remaining_upload_parts`, `flag_reason_for_error` and `plan_consolidation` have no caller in `crates/app/src`. Is app recovery meant to consume them?
- `crates/app/src/sync_flow.rs:120` matches `PollAction::ResumeAfterRotation { .. }`, so its `request_password` flag has no effect.
- `crates/vfs/src/query.rs:10,30` implements `Tree::search` and `Tree::list_children`, which only tests call; production listing and search go through SQLite (`crates/app/src/queries/mod.rs:185`).
