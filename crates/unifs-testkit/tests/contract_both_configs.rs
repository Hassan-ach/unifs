#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §8, §11: the same suite passes on the Drive stand-in factory (alignment
//! 262144, range reads on) and on alignment 1 with range reads off — the second
//! run takes the range_unsupported branch — and both runs accept whichever quota
//! shape the factory reports.

mod common;

use unifs_provider_api::QuotaState;
use unifs_testkit::Outcome;

fn quota_shapes() -> [QuotaState; 3] {
    [
        QuotaState::Finite { total_bytes: common::DEFAULT_TOTAL, used_bytes: 0 },
        QuotaState::Unlimited { used_bytes: 1_024 },
        QuotaState::Unknown { used_bytes: None },
    ]
}

#[test]
fn the_suite_passes_on_the_drive_stand_in_factory() {
    for quota in quota_shapes() {
        let (factory, host, account) =
            common::connect_config(common::DEFAULT_ALIGNMENT, true, quota);
        let report = common::run_contract(common::contract_input(&factory, account));

        assert!(host.open_url_calls() == 0);
        assert_eq!(report.rows.len(), 26);
        for row in &report.rows {
            assert_eq!(row.outcome, Outcome::Passed, "row {} failed: {row:?}", row.case);
        }
    }
}

#[test]
fn the_suite_passes_on_alignment_one_with_range_reads_off() {
    for quota in quota_shapes() {
        let (factory, host, account) = common::connect_config(1, false, quota);
        let report = common::run_contract(common::contract_input(&factory, account));

        assert!(host.open_url_calls() == 0);
        assert_eq!(report.rows.len(), 26);
        for row in &report.rows {
            assert_eq!(row.outcome, Outcome::Passed, "row {} failed: {row:?}", row.case);
        }
        // The second run takes the range_unsupported branch and still passes the
        // range case (spec §11).
        assert_eq!(report.rows[14].case, "download_range");
        assert_eq!(report.rows[14].outcome, Outcome::Passed);
    }
}
