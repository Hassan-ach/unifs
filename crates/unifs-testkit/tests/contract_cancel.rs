#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use unifs_testkit::{Outcome, Token};

#[test]
fn a_presend_flag_cancels_the_send_and_stores_nothing() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    let row = &report.rows[22];
    assert_eq!(row.case, "cancel_send");
    assert_eq!(row.outcome, Outcome::Passed, "the cancelled send holds: {row:?}");
    assert_eq!(row.detail, "ok");
    assert_eq!(row.expected, Token::Ok);
    assert_eq!(row.actual, Token::Ok);
}

#[test]
fn a_non_zero_confirmed_offset_after_a_cancelled_send_compares_equal_and_differ() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let input = common::contract_input(&factory, account);
    let input = common::with_faux_provider(input, common::FauxMode::BadResumeOffset);
    let report = common::run_contract(input);

    let row = &report.rows[22];
    assert_eq!(row.case, "cancel_send");
    assert_eq!(row.outcome, Outcome::Failed, "the wrong offset fails the case: {row:?}");
    assert_eq!(row.detail, "code");
    assert_eq!(row.expected, Token::Equal, "the offset was expected to match");
    assert_eq!(row.actual, Token::Differ, "the offset differs and is not a provider code");
}

#[test]
fn a_preread_flag_cancels_and_a_later_read_still_returns_abc() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    let row = &report.rows[23];
    assert_eq!(row.case, "cancel_read");
    assert_eq!(row.outcome, Outcome::Passed, "{row:?}");
    assert_eq!(row.detail, "ok");
    assert_eq!(row.expected, Token::Ok);
    assert_eq!(row.actual, Token::Ok);
}

#[test]
fn a_prewrite_flag_cancels_the_list_and_a_later_list_returns_a_page() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    let row = &report.rows[24];
    assert_eq!(row.case, "cancel_list");
    assert_eq!(row.outcome, Outcome::Passed, "{row:?}");
    assert_eq!(row.detail, "ok");
    assert_eq!(row.expected, Token::Ok);
    assert_eq!(row.actual, Token::Ok);
}
