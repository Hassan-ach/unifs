#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §6.2 cases 1–4, §6.2.1: the mock identifies as `gdrive`, capabilities
//! pass their checks with alignment at least 1 and algorithm md5, account info
//! and restore return the same display identifier and an accepted quota shape,
//! and restore of empty credentials fails with the provider's own code.

mod common;

use unifs_testkit::{Outcome, Token};

#[test]
fn identity_capabilities_account_info_and_restore_pass() {
    let (factory, host, account) = common::connect(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    assert!(host.open_url_calls() == 0, "authorization never opens the browser");
    assert_eq!(report.rows.len(), 26, "the report holds all 26 cases in order");

    let cases = ["identify", "capabilities", "account_info", "restore"];
    for (index, name) in cases.iter().enumerate() {
        let row = &report.rows[index];
        assert_eq!(row.case, *name, "case {index} is {name} in section 6.2 order");
        assert_eq!(row.outcome, Outcome::Passed, "case {name} passes on the mock");
        assert_eq!(row.detail, "ok", "a passed row has detail ok");
        assert_eq!(row.expected, Token::Ok, "a passed row expects ok");
        assert_eq!(row.actual, Token::Ok, "a passed row reports ok");
    }
}

#[test]
fn restore_of_empty_credentials_fails_with_the_provider_code() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let mut input = common::contract_input(&factory, account);
    input.credentials = Vec::new();
    let report = common::run_contract(input);

    let restore = &report.rows[3];
    assert_eq!(restore.case, "restore");
    assert_eq!(restore.outcome, Outcome::Failed);
    assert_eq!(restore.detail, "code");
    assert_eq!(restore.expected, Token::Ok, "restore was expected to succeed");
    assert_eq!(restore.actual, Token::Code("provider.credentials.empty"));
    for row in &report.rows[..3] {
        assert_eq!(row.outcome, Outcome::Passed, "earlier cases still pass: {}", row.case);
    }
}

/// A factory that restores a provider whose display identifier differs from
/// case 3's fails case 4 as a display comparison (spec §6.2 case 4).
#[test]
fn a_restored_display_identifier_that_differs_fails_the_display_check() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let faux =
        common::faux_restore_factory(factory, common::FauxMode::Display("different-account-label"));
    let report = common::run_contract(common::contract_input_dyn(faux, account));

    let row = &report.rows[3];
    assert_eq!(row.case, "restore");
    assert_eq!(row.outcome, Outcome::Failed, "the labels differ: {row:?}");
    assert_eq!(row.detail, "display");
    assert_eq!(row.expected, Token::Equal, "the label was expected to match case 3");
    assert_eq!(row.actual, Token::Differ);
}

#[test]
fn the_report_holds_every_case_in_section_6_2_order() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    let names = [
        "identify",
        "capabilities",
        "account_info",
        "restore",
        "ensure_data",
        "ensure_vault",
        "ensure_recovery",
        "upload_empty",
        "upload_short",
        "upload_hidden",
        "resume_partial",
        "resume_bad_offset",
        "finish_incomplete",
        "download_full",
        "download_range",
        "download_missing",
        "stat_missing",
        "find_duplicates",
        "list_pages",
        "list_missing_location",
        "delete_one",
        "delete_missing",
        "cancel_send",
        "cancel_read",
        "cancel_list",
        "cleanup",
    ];
    assert_eq!(names.len(), 26, "section 6.2 has 26 cases");
    for (row, name) in report.rows.iter().zip(names) {
        assert_eq!(row.case, name, "rows follow section 6.2 order");
    }
}
