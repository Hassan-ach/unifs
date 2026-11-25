# unifs-types CBOR fixtures

Golden logical CBOR for `SnapshotPayload` and vault operations (specs/unifs-types.md §12).

Encoded with `ciborium` from serde types. Map key order follows serde’s struct field order (stable for a given Rust type layout). Re-run the snapshot golden test after intentional schema changes.