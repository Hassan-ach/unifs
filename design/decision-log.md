# Implementation decision log

Decisions taken while implementing the GPUI plan, recorded for later review.
Each entry names the unit, the conflict or gap, the decision, and the evidence.

## 2026-11-30 — W0h recovery acknowledgment

**Conflict:** create/rotate clear old recovery copies before the user sees the
new keys, but the plan needed a local "not acknowledged" state and a way for
`Done` to clear it without a confirmation journal.

**Decision:**
- Backend state lives in SQLite (`SCHEMA_V3`, table `recovery_ack`, one row per
  vault), exposed as `RecoveryStatusReport.acknowledged`.
- Add a new bus command `AcknowledgeRecoveryKeys` and result
  `RecoveryKeysAcknowledged`. `Done` on the create/rotate handoff sends it;
  confirmation of a pending replacement keeps `ConfirmRecoveryKeysSaved`.
- Rationale: reusing `ConfirmRecoveryKeysSaved` for create/rotate would change
  its semantics and break the pending-journal check; a separate command keeps
  both flows explicit.
- Rotation rollback remains out of scope; its remedy is Regenerate. Pending
  `RecoverySetReplacement` still rolls back on restart.

**Evidence:** `crates/db/src/schema.rs`, `crates/protocol/src/{command,result}.rs`,
`crates/app/src/vault_create.rs`, `vault_rotation.rs`, `vault_recovery.rs`.

## 2026-11-30 — W0d scope

**Conflict:** the plan wanted every async reply keyed by generation and
session/workflow identity, but each query type has a different owner.

**Decision:** one `data_generation` on `Workspace`, incremented whenever the
session or launch changes (boot reload, overflow recovery, lock/unlock). Every
query task captures it and discards replies from an older generation. Folder
and search additionally keep their own `files_generation` for navigation
races. Task handles are pruned to a bounded number.

## 2026-11-30 — W0g restore removal

**Decision:** remove `Restore existing data` rather than rebuild a second
unlock entry point. A fresh device with an existing vault reaches password
unlock and the recovery-key form from the normal locked surface; a regression
test proves it.
