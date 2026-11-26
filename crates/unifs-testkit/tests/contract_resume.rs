#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §6.2.2, cases 11–13: a two-piece resume completes on the original and
//! the restored provider, a wrong-offset send is rejected with its context, and
//! a finish before any byte leaves the session open.

mod common;

use unifs_testkit::{Outcome, Token};

/// The resume payload: byte at index i is the remainder of i divided by 251
/// (spec §5.3).
fn resume_payload(alignment: u64) -> Vec<u8> {
    (0..alignment + 1).map(|index| (index % 251) as u8).collect()
}

#[test]
fn the_two_piece_resume_completes_on_both_providers() {
    let (factory, host, account) = common::connect(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    assert!(host.open_url_calls() == 0);
    let row = &report.rows[10];
    assert_eq!(row.case, "resume_partial");
    assert_eq!(row.outcome, Outcome::Passed, "the resume completes: {row:?}");
    assert_eq!(row.detail, "ok");
    assert_eq!(row.expected, Token::Ok);
    assert_eq!(row.actual, Token::Ok);
}

#[test]
fn a_wrong_offset_first_send_is_rejected_with_its_context() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    let row = &report.rows[11];
    assert_eq!(row.case, "resume_bad_offset");
    assert_eq!(row.outcome, Outcome::Passed, "the offset mismatch holds: {row:?}");
    assert_eq!(row.detail, "ok");
    assert_eq!(row.expected, Token::Ok);
    assert_eq!(row.actual, Token::Ok);
}

#[test]
fn a_finish_before_any_byte_leaves_the_session_open() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    let row = &report.rows[12];
    assert_eq!(row.case, "finish_incomplete");
    assert_eq!(row.outcome, Outcome::Passed, "the incomplete finish stays open: {row:?}");
    assert_eq!(row.detail, "ok");
    assert_eq!(row.expected, Token::Ok);
    assert_eq!(row.actual, Token::Ok);
}

#[test]
fn the_resume_payload_skips_no_index_of_the_remainder_rule() {
    let payload = resume_payload(2);
    assert_eq!(payload.len(), 3);
    assert_eq!(payload, vec![0, 1, 2], "byte i is i % 251");
    assert_eq!(resume_payload(0).len(), 1, "alignment 1 in the second config gives one byte");
}

/// An alignment whose twice is not representable cannot build section 5.3's
/// objects: both resume cases fail with the capabilities code instead of
/// aborting the run (spec §5.3, §6.2.2).
#[test]
fn an_absurd_alignment_fails_the_resume_cases_instead_of_aborting() {
    let (factory, _host, account) =
        common::connect_config(u64::MAX, true, common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    let partial = &report.rows[10];
    assert_eq!(partial.case, "resume_partial");
    assert_eq!(
        partial.outcome,
        Outcome::Failed,
        "the alignment-plus-one payload is unbuildable: {partial:?}"
    );
    assert_eq!(partial.detail, "code");
    assert_eq!(partial.expected, Token::Ok);
    assert_eq!(partial.actual, Token::Code("provider.capabilities.alignment"));

    let bad = &report.rows[11];
    assert_eq!(bad.case, "resume_bad_offset");
    assert_eq!(bad.outcome, Outcome::Failed, "twice the alignment overflows: {bad:?}");
    assert_eq!(bad.detail, "code");
    assert_eq!(bad.expected, Token::Ok);
    assert_eq!(bad.actual, Token::Code("provider.capabilities.alignment"));
}

/// An alignment past the suite's fixture ceiling cannot build section 5.3's
/// objects within one chunk: both resume cases fail with the capabilities code
/// instead of attempting the allocation (spec §6.2.2, §14 decision log).
#[test]
fn an_alignment_past_the_chunk_cap_fails_the_resume_cases() {
    let (factory, _host, account) = common::connect_config(
        unifs_provider_api::DOWNLOAD_CHUNK_MAX + 1,
        true,
        common::standard_quota(),
    );
    let report = common::run_contract(common::contract_input(&factory, account));

    let partial = &report.rows[10];
    assert_eq!(partial.case, "resume_partial");
    assert_eq!(
        partial.outcome,
        Outcome::Failed,
        "the alignment is past the fixture ceiling: {partial:?}"
    );
    assert_eq!(partial.detail, "code");
    assert_eq!(partial.expected, Token::Ok);
    assert_eq!(partial.actual, Token::Code("provider.capabilities.alignment"));

    let bad = &report.rows[11];
    assert_eq!(bad.case, "resume_bad_offset");
    assert_eq!(bad.outcome, Outcome::Failed, "the object is past the ceiling: {bad:?}");
    assert_eq!(bad.detail, "code");
    assert_eq!(bad.expected, Token::Ok);
    assert_eq!(bad.actual, Token::Code("provider.capabilities.alignment"));
}
