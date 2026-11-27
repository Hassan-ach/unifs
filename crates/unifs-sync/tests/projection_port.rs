#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use unifs_sync::{apply_winner, rebuild_projection, Error, ProjectionPort};
use unifs_types::{ChangeRecordHeader, ErrorKind};

use support::{device, revision, timestamp, vault_id};

fn record() -> ChangeRecordHeader {
    ChangeRecordHeader {
        vault_id: vault_id(),
        revision: revision(2),
        base_revision: revision(1),
        device_id: device(200),
        created_at: timestamp(1_700_000_000_000),
        operations: vec![support::create_folder(10, 1, "docs")],
    }
}

struct RecordingPort {
    applied: Vec<ChangeRecordHeader>,
    rebuilt: bool,
}

impl ProjectionPort for RecordingPort {
    fn apply_record(&mut self, record: &ChangeRecordHeader) -> Result<(), Error> {
        self.applied.push(record.clone());
        Ok(())
    }

    fn rebuild(&mut self) -> Result<(), Error> {
        self.rebuilt = true;
        Ok(())
    }
}

#[test]
fn a_winning_record_is_handed_to_the_projection() {
    let mut port = RecordingPort { applied: Vec::new(), rebuilt: false };
    let record = record();
    apply_winner(&mut port, &record).unwrap();
    assert_eq!(port.applied, vec![record]);
    assert!(!port.rebuilt);
}

#[test]
fn a_rebuild_is_handed_to_the_projection() {
    let mut port = RecordingPort { applied: Vec::new(), rebuilt: false };
    rebuild_projection(&mut port).unwrap();
    assert!(port.rebuilt);
    assert!(port.applied.is_empty());
}

struct FailingPort {
    apply_fails: bool,
}

impl ProjectionPort for FailingPort {
    fn apply_record(&mut self, _record: &ChangeRecordHeader) -> Result<(), Error> {
        if self.apply_fails {
            Err(Error::projection_apply())
        } else {
            Ok(())
        }
    }

    fn rebuild(&mut self) -> Result<(), Error> {
        Err(Error::projection_rebuild())
    }
}

#[test]
fn an_apply_failure_keeps_the_stable_code() {
    let mut port = FailingPort { apply_fails: true };
    let error = apply_winner(&mut port, &record()).unwrap_err();
    assert_eq!(error.code(), "sync.projection.apply");
    assert_eq!(error.stable_kind(), ErrorKind::Transient);
}

#[test]
fn a_rebuild_failure_keeps_the_stable_code() {
    let mut port = FailingPort { apply_fails: false };
    let error = rebuild_projection(&mut port).unwrap_err();
    assert_eq!(error.code(), "sync.projection.rebuild");
    assert_eq!(error.stable_kind(), ErrorKind::Transient);
}
