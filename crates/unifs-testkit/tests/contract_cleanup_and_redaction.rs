#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §6.2.6, §7.1, §9: cleanup deletes every finished file id this run still
//! owns and nothing else; no credential string reaches a rendered Debug.

mod common;

use unifs_provider_api::{LocationKind, ProviderFactory};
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

/// After a passing cleanup the vault and recovery folders still resolve to
/// their pre-run ids (spec §6.2.6: cleanup deletes finished file ids and not
/// location folders). The mock's ids are counter-based, so a folder that
/// cleanup had deleted and a new ensure recreated would come back under a new
/// id, which is what this double proves cleanup does not do.
#[test]
fn after_a_passing_cleanup_the_locations_still_resolve_to_the_same_ids() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let credentials = account.credentials.bytes().to_vec();
    let before = factory.restore(&credentials).expect("the mock restores");
    let before_vault =
        common::block_on(before.ensure_location(LocationKind::Vault)).expect("vault ensure");
    let before_recovery =
        common::block_on(before.ensure_location(LocationKind::Recovery)).expect("recovery ensure");
    drop(before);

    let report = common::run_contract(common::contract_input(&factory, account));
    let row = &report.rows[25];
    assert_eq!(row.case, "cleanup");
    assert_eq!(row.outcome, Outcome::Passed, "the cleanup holds: {row:?}");

    let after = factory.restore(&credentials).expect("the mock restores");
    let after_vault =
        common::block_on(after.ensure_location(LocationKind::Vault)).expect("vault ensure");
    let after_recovery =
        common::block_on(after.ensure_location(LocationKind::Recovery)).expect("recovery ensure");
    assert_eq!(before_vault, after_vault, "the vault id survives cleanup");
    assert_eq!(before_recovery, after_recovery, "the recovery id survives cleanup");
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
