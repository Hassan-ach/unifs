#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §5.3, §6.2, §7.1: the suite validates the prefix and the page cap before
//! any provider call; a rejected input returns `testkit.input.invalid` whose
//! rendering shows the code, the detail token, and the rejected number only.

mod common;

use unifs_testkit::kind_of;
use unifs_types::ErrorKind;

#[test]
fn accepted_prefixes_run_the_suite() {
    for prefix in [&b"t"[..], b"0123456789abcdef", b"A-Z_a-z-.9"] {
        let (factory, _host, account) = common::connect(common::standard_quota());
        let mut input = common::contract_input(&factory, account);
        input.prefix = prefix.to_vec();

        let report = common::try_run_contract(input).expect("an accepted prefix runs the suite");
        assert_eq!(report.rows[0].case, "identify", "the cases ran for {prefix:?}");
    }
}

#[test]
fn rejected_prefixes_return_the_prefix_token_without_a_number() {
    for prefix in [&b""[..], b"0123456789abcdefg", b"t ", b"t/", b"t:", b"t+", &[0x80]] {
        let (factory, _host, account) = common::connect(common::standard_quota());
        let mut input = common::contract_input(&factory, account);
        input.prefix = prefix.to_vec();

        let error = common::try_run_contract(input).expect_err("a rejected prefix");
        assert_eq!(error.code(), "testkit.input.invalid");
        assert_eq!(error.detail(), "prefix");
        assert_eq!(kind_of(&error), ErrorKind::Bug);
        // The prefix context is only the detail token (spec §7.1): no number, no bytes.
        assert_eq!(format!("{error}"), "testkit.input.invalid prefix");
        assert_eq!(format!("{error:?}"), "testkit.input.invalid prefix");
    }
}

#[test]
fn accepted_page_caps_run_the_suite() {
    for page_cap in [1, 1_000, 10_000] {
        let (factory, _host, account) = common::connect(common::standard_quota());
        let mut input = common::contract_input(&factory, account);
        input.page_cap = page_cap;

        let report = common::try_run_contract(input).expect("an accepted page cap");
        assert_eq!(report.rows[0].case, "identify", "the cases ran for {page_cap}");
    }
}

#[test]
fn rejected_page_caps_carry_the_rejected_number() {
    for page_cap in [0, 10_001, u64::MAX] {
        let (factory, _host, account) = common::connect(common::standard_quota());
        let mut input = common::contract_input(&factory, account);
        input.page_cap = page_cap;

        let error = common::try_run_contract(input).expect_err("a rejected page cap");
        assert_eq!(error.code(), "testkit.input.invalid");
        assert_eq!(error.detail(), "page_cap");
        assert_eq!(kind_of(&error), ErrorKind::Bug);
        assert_eq!(format!("{error}"), format!("testkit.input.invalid page_cap {page_cap}"));
        assert_eq!(format!("{error:?}"), format!("testkit.input.invalid page_cap {page_cap}"));
    }
}

#[test]
fn the_prefix_is_checked_before_the_page_cap() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let mut input = common::contract_input(&factory, account);
    input.prefix = b"t t".to_vec();
    input.page_cap = 0;

    let error = common::try_run_contract(input).expect_err("both inputs rejected");
    assert_eq!(error.detail(), "prefix", "the prefix check comes first (spec §6.2)");
}

#[test]
fn the_input_debug_renders_the_prefix_and_cap_but_not_the_credentials() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let input = common::contract_input(&factory, account);

    let rendered = format!("{input:?}");
    assert!(rendered.contains("[redacted]"), "credentials are redacted: {rendered}");
    assert!(rendered.contains("page_cap: 1000"), "the page cap renders: {rendered}");
    assert!(rendered.contains("prefix"), "the prefix renders: {rendered}");
    // The mock credential bytes are 0x01 followed by a big-endian counter; no
    // printable form of them may appear either.
    assert!(!rendered.contains("credentials: [1"), "raw credential bytes: {rendered}");
}
