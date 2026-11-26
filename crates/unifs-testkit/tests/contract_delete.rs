#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §6.2 cases 21–22: deleting the first duplicate leaves the survivor
//! readable and the deleted id unstattable, and a second delete of that id
//! reports `provider.delete.not_found`.

mod common;

use unifs_testkit::{Outcome, Token};

#[test]
fn deleting_the_first_duplicate_keeps_the_survivor_readable() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    let row = &report.rows[20];
    assert_eq!(row.case, "delete_one");
    assert_eq!(row.outcome, Outcome::Passed, "the delete holds: {row:?}");
    assert_eq!(row.detail, "ok");
    assert_eq!(row.expected, Token::Ok);
    assert_eq!(row.actual, Token::Ok);
}

#[test]
fn a_second_delete_of_the_same_id_reports_not_found() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    let row = &report.rows[21];
    assert_eq!(row.case, "delete_missing");
    assert_eq!(row.outcome, Outcome::Passed, "{row:?}");
    assert_eq!(row.detail, "ok");
    assert_eq!(row.expected, Token::Ok);
    assert_eq!(row.actual, Token::Ok);
}
