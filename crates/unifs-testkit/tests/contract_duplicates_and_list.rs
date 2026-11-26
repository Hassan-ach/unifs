#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §6.2.4, cases 18–20: two `dup` objects are found and accepted, the
//! page-size-1 walk contains every finished id and stops at the cap, and the
//! missing location is refused with `provider.location.not_found`.

mod common;

use unifs_testkit::{Outcome, Token};

#[test]
fn two_dup_objects_are_found_exactly() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    let row = &report.rows[17];
    assert_eq!(row.case, "find_duplicates");
    assert_eq!(row.outcome, Outcome::Passed, "the two dup objects are found: {row:?}");
    assert_eq!(row.detail, "ok");
    assert_eq!(row.expected, Token::Ok);
    assert_eq!(row.actual, Token::Ok);
}

#[test]
fn the_page_size_one_walk_contains_every_finished_id() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    let row = &report.rows[18];
    assert_eq!(row.case, "list_pages");
    assert_eq!(row.outcome, Outcome::Passed, "the walk holds: {row:?}");
    assert_eq!(row.detail, "ok");
    assert_eq!(row.expected, Token::Ok);
    assert_eq!(row.actual, Token::Ok);
}

#[test]
fn the_missing_location_is_refused() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    let row = &report.rows[19];
    assert_eq!(row.case, "list_missing_location");
    assert_eq!(row.outcome, Outcome::Passed, "{row:?}");
    assert_eq!(row.detail, "ok");
    assert_eq!(row.expected, Token::Ok);
    assert_eq!(row.actual, Token::Ok);
}

#[test]
fn a_small_page_cap_still_walks_every_finished_id() {
    // Six ids are finished by case 18, so a cap of 6 pages must not trip
    // `page_cap` (spec §6.2.4: stopping at the cap fails only when a finished id
    // was not seen).
    let (factory, _host, account) = common::connect(common::standard_quota());
    let mut input = common::contract_input(&factory, account);
    input.page_cap = 6;
    let report = common::run_contract(input);

    let row = &report.rows[18];
    assert_eq!(row.case, "list_pages");
    assert_eq!(row.outcome, Outcome::Passed, "a cap of 6 covers the six ids: {row:?}");
}

#[test]
fn a_cap_below_the_finished_count_fails_with_the_page_cap_token() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let mut input = common::contract_input(&factory, account);
    input.page_cap = 3;
    let report = common::run_contract(input);

    let row = &report.rows[18];
    assert_eq!(row.case, "list_pages");
    assert_eq!(row.outcome, Outcome::Failed, "three pages cannot reach six ids");
    assert_eq!(row.detail, "page_cap");
    assert_eq!(row.expected, Token::Equal);
    assert_eq!(row.actual, Token::Differ);
}
