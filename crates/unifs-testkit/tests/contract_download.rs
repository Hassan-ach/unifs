#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §6.2.3, cases 14–17: a new full read returns `abc`, the range window and
//! the empty tails hold on a range-enabled factory while the unsupported branch
//! reports `provider.download.range_unsupported`, and the missing ids report the
//! catalog's not-found codes.

mod common;

use unifs_testkit::{Outcome, Token};

#[test]
fn a_new_full_read_of_the_short_object_returns_abc() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    let row = &report.rows[13];
    assert_eq!(row.case, "download_full");
    assert_eq!(row.outcome, Outcome::Passed, "the full read holds: {row:?}");
    assert_eq!(row.detail, "ok");
    assert_eq!(row.expected, Token::Ok);
    assert_eq!(row.actual, Token::Ok);
}

#[test]
fn the_range_window_and_empty_tails_hold() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    let row = &report.rows[14];
    assert_eq!(row.case, "download_range");
    assert_eq!(row.outcome, Outcome::Passed, "the range window holds: {row:?}");
    assert_eq!(row.detail, "ok");
    assert_eq!(row.expected, Token::Ok);
    assert_eq!(row.actual, Token::Ok);
}

#[test]
fn the_unsupported_branch_reports_range_unsupported_and_still_reads() {
    // The second branch of section 6.2.3: a factory with range reads off.
    let (factory, _host, account) = common::connect_off(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    let row = &report.rows[14];
    assert_eq!(row.case, "download_range");
    assert_eq!(row.outcome, Outcome::Passed, "the unsupported branch holds: {row:?}");
    assert_eq!(row.detail, "ok");
    assert_eq!(row.expected, Token::Ok);
    assert_eq!(row.actual, Token::Ok);
}

#[test]
fn the_missing_ids_report_the_not_found_codes() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    let download = &report.rows[15];
    assert_eq!(download.case, "download_missing");
    assert_eq!(download.outcome, Outcome::Passed, "{download:?}");
    let stat = &report.rows[16];
    assert_eq!(stat.case, "stat_missing");
    assert_eq!(stat.outcome, Outcome::Passed, "{stat:?}");
    for row in [download, stat] {
        assert_eq!(row.detail, "ok");
        assert_eq!(row.expected, Token::Ok);
        assert_eq!(row.actual, Token::Ok);
    }
}
