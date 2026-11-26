#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §6.2.6, §7.1, §9: cleanup deletes every finished file id this run still
//! owns and nothing else; no credential string reaches a rendered Debug.

mod common;

use unifs_testkit::{Outcome, Token};

#[test]
fn cleanup_removes_the_finished_names_and_keeps_the_locations() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    let row = &report.rows[25];
    assert_eq!(row.case, "cleanup");
    assert_eq!(row.outcome, Outcome::Passed, "the cleanup holds: {row:?}");
    assert_eq!(row.detail, "ok");
    assert_eq!(row.expected, Token::Ok);
    assert_eq!(row.actual, Token::Ok);
}

#[test]
fn no_credential_string_reaches_the_rendered_input_or_error() {
    let marker = "secret-sample-credential-2026";
    let (factory, _host, account) = common::connect(common::standard_quota());
    let mut input = common::contract_input(&factory, account);
    input.credentials = marker.as_bytes().to_vec();

    // The input's Debug shows the prefix and the page cap, with credentials
    // redacted (spec §9).
    let rendered = format!("{input:?}");
    assert!(!rendered.contains(marker), "credentials leak in the input debug: {rendered}");
    assert!(rendered.contains("[redacted]"), "credentials are redacted: {rendered}");

    // The rejected-input error carries the detail token and the number only
    // (spec §7.1); the marker bytes are never rendered.
    input.prefix = b"not valid".to_vec();
    let error = common::try_run_contract(input).expect_err("the prefix is rejected");
    let rendered = format!("{error:?}");
    assert!(!rendered.contains(marker), "credentials leak in the error debug: {rendered}");
    assert_eq!(rendered, "testkit.input.invalid prefix");
}

#[test]
fn no_credential_string_reaches_the_rendered_token_or_page_cap_context() {
    let marker = "secret-sample-credential-2026";
    let (factory, _host, account) = common::connect(common::standard_quota());
    let mut input = common::contract_input(&factory, account);
    input.credentials = marker.as_bytes().to_vec();
    input.page_cap = 0;

    let error = common::try_run_contract(input).expect_err("the page cap is rejected");
    let rendered = format!("{error:?}");
    assert!(!rendered.contains(marker), "credentials leak in the error: {rendered}");
    assert_eq!(rendered, "testkit.input.invalid page_cap 0");
}
