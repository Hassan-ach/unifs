# Placement and splitting

## What it is

Placement decides which account stores which bytes of a file. It turns one stored size and a list of accounts with free space into a plan: an ordered list of parts, each a contiguous byte range of the file assigned to one account. A reservation is the second half of the same decision: it records the bytes a running operation has promised to each account so that the next plan sees them as used.

```mermaid
flowchart LR
    A["stored size"] --> P["plan_placement"]
    B["AccountSpace list: capacity, reserved, headroom"] --> P
    P --> C["ordered parts: index, offset, length, account"]
    C --> R["aggregate_plan"]
    R --> S["reservation rows per account"]
```

## Why the project uses it

A file can be larger than any single account's remaining space, so it must be split. At the same time, an upload has not consumed provider space when it starts, so two concurrent uploads would otherwise both plan into the same free bytes and the later one would fail at the provider. Placement solves the first problem; reservations solve the second. Placement is pure and deterministic, so it is testable without a provider, a clock or a database.

```mermaid
flowchart TD
    subgraph WITHOUT["without reservations"]
        A1["upload A plans 10 GiB"] --> A2["upload B plans the same 10 GiB"]
        A2 --> A3["provider rejects B when space runs out"]
    end
    subgraph WITH["with reservations"]
        B1["upload A reserves its parts"] --> B2["upload B sees reduced free space"]
        B2 --> B3["B plans only what is left"]
    end
```

## How it works in Unifs

### Inputs

Placement takes the stored size and one `AccountSpace` per candidate account ([`AccountSpace`](../api/storage/struct.AccountSpace.html)):

| Field | Meaning |
| --- | --- |
| `account_id` | Target account |
| `status` | Only `Active` accounts are considered |
| `priority` | Position in the active provider list; lower wins a tie |
| `capacity` | `Known(bytes)`, `Unlimited` or `Unknown` |
| `reserved_bytes` | Sum of the reservations held for this account |
| `headroom_bytes` | Free space kept out of every plan |

Free space is computed as `capacity - reserved_bytes - headroom_bytes`, saturating at zero ([`available_bytes`](../api/storage/struct.AccountSpace.html#method.available_bytes)). `Known` uses its byte count, `Unlimited` uses `u64::MAX`, and `Unknown` uses zero.

```mermaid
flowchart LR
    CAP["capacity: Known, Unlimited, Unknown"] --> AVAIL["available_bytes"]
    RES["reserved_bytes"] --> AVAIL
    HEAD["headroom_bytes"] --> AVAIL
    AVAIL --> SORT["drop inactive, reject duplicates, sort by priority then id"]
```

`app` builds these values fresh for each upload in `account_spaces`: capacity from the provider's `QuotaState`, reserved bytes from the `reservations` table, headroom from `placement.headroom` (default 100 MiB). It calls `account_info` once per active account.

### Planning

[`plan_placement`](../api/storage/fn.plan_placement.html) is a pure function that chooses accounts for the requested stored size.

```mermaid
flowchart TD
    A["stored_size"] --> B{"stored_size == 0?"}
    B -- yes --> C["no parts"]
    B -- no --> D{"any active account with free >= stored_size?"}
    D -- yes --> E["one part on the smallest such account"]
    D -- no --> F{"total free >= stored_size?"}
    F -- no --> G["storage.placement.insufficient_space"]
    F -- yes --> H["parts from the largest free space downwards"]
```

1. Inactive accounts are dropped, duplicate account ids are rejected (`storage.placement.overflow`), and the rest are sorted by priority, then account id.
2. A stored size of zero produces no parts.
3. If at least one account fits the whole file, the smallest account that fits receives one part. This is best fit: it leaves larger accounts free for larger files. Equal free space breaks to lower priority, then lower account id.
4. If no account fits, total free space is compared with the stored size. Too little fails with `InsufficientSpace { required, available }` before any part is created.
5. Otherwise accounts are taken from the largest free space downwards. Each takes `min(free, remaining)` bytes, producing parts in that order.
6. Parts get sequential indices from 0 and contiguous byte offsets from 0.

A part boundary falls on an arbitrary byte. It is not aligned to a container segment (default 1 MiB) or to a transport piece (default 8 MiB). An encrypted segment can therefore span two parts; the download pipeline reads parts in order and feeds one decoder.

Stored size is placed, not plaintext size. An empty unencrypted file has stored size zero and produces no parts. An empty encrypted file has stored size 73 (`57`-byte header plus one 16-byte tag) and produces one part.

### Reservations

[`aggregate_plan`](../api/storage/fn.aggregate_plan.html) sums a plan's parts per account. [`reserve_plan`](../api/storage/fn.reserve_plan.html) writes one [`Reservation`](../api/storage/struct.Reservation.html) per account, and [`release_plan`](../api/storage/fn.release_plan.html) deletes all rows of one transaction.

Each row is `(transaction_id, account_id, reserved_bytes)` with `transaction_id` the 16-byte operation id and `reserved_bytes >= 0` ([db](../crates/db.md)). The primary key is the pair, so one operation holds at most one row per account. Reservations are written after the upload journal enters `Reserved`, and the database rejects a reservation whose journal row is missing or no longer pending.

A reservation is released in three cases: the upload's vault commit finishes, an upload is rolled back, or startup finds a reservation whose journal is not pending (`release_orphaned_reservations`). A migration releases its reservations per destination account.

```mermaid
flowchart TD
    PLAN["PlacementPlan"] --> AGG["aggregate_plan: sum per account"]
    AGG --> RESERVE["reserve_plan: one row per account"]
    RESERVE --> LIVE["row exists while the journal is pending"]
    LIVE --> CASE{"why is it released?"}
    CASE -- "vault commit finished" --> GONE["release_plan"]
    CASE -- "upload rolled back" --> GONE
    CASE -- "startup finds no pending journal" --> ORPHAN["release_orphaned_reservations"]
    GONE --> FREE["free space returns to the account"]
    ORPHAN --> FREE
```

[`stale_reservations`](../api/storage/fn.stale_reservations.html) and [`reconcile_reservations`](../api/storage/fn.reconcile_reservations.html) compute and apply the same idea in one step; the app uses the database query instead.

### Migration and consolidation

[`plan_migration`](../api/storage/fn.plan_migration.html) takes the parts that must leave an account and plans their copies on the remaining accounts. Each source part is placed whole on the smallest account that fits, or split across several from the largest free space downwards. Every replacement part keeps `file_id`, source part index, source byte offset and the file offset it covers.

`app` uses this when an account is removed: it copies each part to the other accounts, merges kept and migrated parts, re-indexes the result by offset, commits the new part list, and then deletes the old objects ([app](../crates/app.md)).

[`plan_consolidation`](../api/storage/fn.plan_consolidation.html) re-runs placement for an existing file and returns a plan only when the new part count is lower. It has no production caller.

```mermaid
flowchart LR
    SRC["leaving account: source parts"] --> PM["plan_migration"]
    OTH["remaining AccountSpace list"] --> PM
    PM --> WHOLE["whole part on the smallest account that fits"]
    PM --> SPLIT["or split from the largest free space down"]
    WHOLE --> SEG["MigrationSegment: file id, source part index, source offset, target account, file offset, length"]
    SPLIT --> SEG
    SEG --> COMMIT["commit the new PartsSet"]
    COMMIT --> DEL["delete the old objects"]
    CON["plan_consolidation"] -.->|"unused"| PM
```

## Where it lives in the code

| Area | Path |
| --- | --- |
| Free space, ordering, planning, migration, consolidation | `crates/storage/src/placement.rs` ([storage](../crates/storage.md)) |
| Aggregation, reserve, release, stale rows | `crates/storage/src/reservation.rs` |
| Account spaces from quota and database | `crates/app/src/storage_adapters/mod.rs` |
| Upload calls placement and reservations | `crates/storage/src/upload/orchestration.rs` |
| Command that builds the request | `crates/app/src/files/upload.rs` ([app](../crates/app.md)) |
| Migration driver | `crates/app/src/migration/mod.rs` |
| Reservation table and queries | `crates/db/src/control.rs`, `crates/db/src/schema.rs`, `crates/db/src/model.rs` ([db](../crates/db.md)) |
| Quota to capacity | `crates/provider-gdrive/src/quota.rs` ([provider-gdrive](../crates/provider-gdrive.md)) |
| Default headroom | `crates/support/src/config/mod.rs`, `config.toml.example` ([configuration](configuration.md)) |

```mermaid
flowchart TB
    subgraph APP["app"]
        CMD["files/upload.rs: build the request"]
        ADAPT["storage_adapters: account_spaces"]
        MIG["migration: drive the move"]
    end
    subgraph STORAGE["storage"]
        PLACE["placement.rs: plan, migrate, consolidate"]
        RES["reservation.rs: aggregate, reserve, release"]
    end
    subgraph BASES["inputs and persistence"]
        CFG["support: placement.headroom"]
        DB["db: reservations table"]
        QUOTA["provider-gdrive: QuotaState"]
    end
    CMD --> ADAPT
    ADAPT --> QUOTA
    ADAPT --> DB
    ADAPT --> PLACE
    CFG --> ADAPT
    MIG --> PLACE
    PLACE --> RES
    RES --> DB
```

## Rules and invariants

- Placement runs on stored bytes, so encryption overhead is planned and reserved like any other byte.
- Only accounts with status `Active` are used. `Unknown` capacity means zero free space, not unlimited.
- Parts are indexed from 0 and cover `[0, stored_size)` exactly, without gaps or overlap. `validate_part_plans` and `validate_part_records` enforce the same rule on the upload and download sides.
- No part exceeds its account's available bytes at planning time.
- The plan is deterministic for the same inputs: priority then account id breaks every tie.
- A part is never continued into a second provider object.
- A reservation exists only while its journal row is pending, and is removed before an operation is marked complete or rolled back.
- A reservation never exceeds what the plan allocated to that account.
- Planning reads no configuration and performs no I/O; every input is a number.

```mermaid
flowchart TD
    PURE["planning: numbers in, numbers out"] --> IN["stored_size and AccountSpace list"]
    IN --> ACTIVE["only Active accounts"]
    ACTIVE --> UNKNOWN["Unknown capacity means zero free space"]
    UNKNOWN --> COVER["parts cover 0 to stored_size: no gaps, no overlap"]
    COVER --> DET["deterministic: priority then account id"]
    DET --> CAP["no part exceeds available bytes at planning time"]
    CAP --> RES["reservation at most the planned bytes, only while the journal is pending"]
```

## Limitations and trade-offs

- **Placement is greedy and local to one file.** It does not look at other files' parts and never rebalances an existing file. Repeated uploads can leave an account with many small files while another stays empty.
- **Best fit leaves no slack for later parts.** Choosing the smallest account that fits minimises the number of parts but can fill an account down to its headroom.
- **Headroom is uniform.** Every account reserves the same 100 MiB, whatever its size or reliability.
- **The quota is a snapshot.** It comes from one `account_info` call per account, and a failed call aborts the upload. Reservations protect only against operations that use the same database.
- **An account with unknown capacity is unusable.** It is excluded rather than treated as unbounded, so an account whose quota cannot be parsed takes no part in placement.
- **A part boundary can split an encrypted segment.** This costs nothing in correctness, but a partial copy cannot be aligned to crypto segments.
- **Consolidation is defined but unused.** The only planned rewrite is the migration that removes an account.
- **A migration needs room before it frees room.** The old parts are deleted only after the new parts are committed, so the destination accounts must hold the copy while the source still holds the original.

```mermaid
flowchart TD
    PLAN["a placement plan"] --> SEES{"what it accounts for?"}
    SEES -- "one file" --> LOCAL["greedy and local: no rebalancing across files"]
    SEES -- "one quota snapshot" --> SNAP["reservations protect only operations on the same database"]
    SEES -- "best fit" --> FILL["the chosen account can be filled down to its headroom"]
    SEES -- "uniform headroom" --> HEAD["every account keeps the same 100 MiB"]
    SEES -- "migration" --> ROOM["the copy must fit before the old parts are freed"]
    SNAP --> UNPARSED["an account with unparsable quota takes no part"]
```
