use super::*;

#[test]
fn a_provider_that_fails_every_operation_reports_code_rows() {
    let report = run_with(Quirk::AllErr);
    for case in ["capabilities", "account_info", "ensure_data", "ensure_vault", "ensure_recovery"] {
        assert_failed(&report, case, "code");
        let row = report.rows.iter().find(|row| row.case == case).unwrap();
        assert_eq!(row.expected, Token::Ok);
        assert_eq!(row.actual, Token::Code("provider.transient"));
    }

    for case in ["download_missing", "stat_missing"] {
        assert_failed(&report, case, "code");
    }

    assert_failed(&report, "cleanup", "cleanup");

    assert_failed(&report, "upload_empty", "skipped_dependency");
    assert_failed(&report, "resume_partial", "skipped_dependency");
    assert_failed(&report, "find_duplicates", "skipped_dependency");
    assert_failed(&report, "cancel_list", "skipped_dependency");
}
#[test]
fn a_failing_send_reports_code_rows_across_the_upload_cases() {
    let report = run_with(Quirk::SendErr);
    for case in
        ["upload_short", "upload_hidden", "resume_partial", "finish_incomplete", "find_duplicates"]
    {
        assert_failed(&report, case, "code");
    }
}
#[test]
fn a_finish_without_a_checksum_reports_the_checksum_detail() {
    let report = run_with(Quirk::FinishNoChecksum);
    assert_failed(&report, "upload_empty", "checksum");
    let row = report.rows.iter().find(|row| row.case == "upload_empty").unwrap();
    assert_eq!(row.expected, Token::Equal);
    assert_eq!(row.actual, Token::Differ);
}
#[test]
fn a_stat_that_disagrees_with_finish_reports_time_name_and_size() {
    let report = run_with(Quirk::StatTime);
    assert_failed(&report, "upload_empty", "time");

    let report = run_with(Quirk::StatName);
    assert_failed(&report, "upload_empty", "name");

    let report = run_with(Quirk::StatSize);
    assert_failed(&report, "upload_empty", "size");
}
#[test]
fn unsorted_find_results_report_the_order_detail() {
    let report = run_with(Quirk::UnsortedFind);

    assert_failed(&report, "find_duplicates", "order");

    assert_failed(&report, "delete_one", "skipped_dependency");

    let row = report.rows.iter().find(|row| row.case == "cleanup").unwrap();
    assert_eq!(row.outcome, Outcome::Passed, "{row:?}");
}
#[test]
fn wrong_reads_report_bytes_failures_after_the_short_upload() {
    let report = run_with(Quirk::WrongRead);

    let row = report.rows.iter().find(|row| row.case == "upload_short").unwrap();
    assert_eq!(row.outcome, Outcome::Passed, "{row:?}");
    assert_failed(&report, "download_full", "bytes");
    assert_failed(&report, "download_range", "bytes");
    assert_failed(&report, "delete_one", "bytes");
    assert_failed(&report, "cancel_read", "bytes");
}
#[test]
fn a_failing_delete_reports_code_and_cleanup_details() {
    let report = run_with(Quirk::DeleteErr);
    assert_failed(&report, "delete_one", "code");

    assert_failed(&report, "delete_missing", "skipped_dependency");
    assert_failed(&report, "cleanup", "cleanup");
}
#[test]
fn a_failing_resume_reports_code_rows() {
    let report = run_with(Quirk::ResumeErr);
    assert_failed(&report, "resume_partial", "code");
    assert_failed(&report, "finish_incomplete", "code");
}
#[test]
fn a_wrong_confirmed_offset_reports_value_failures() {
    let report = run_with(Quirk::WrongOffset);
    assert_failed(&report, "resume_partial", "bytes");
    assert_failed(&report, "resume_bad_offset", "context");
    assert_failed(&report, "cancel_send", "code");
}
#[test]
fn a_failing_list_reports_code_rows() {
    let report = run_with(Quirk::ListErr);
    assert_failed(&report, "list_pages", "code");
    assert_failed(&report, "cancel_list", "code");
}
#[test]
fn the_clock_debug_renders_the_count_and_overflow_is_rejected() {
    let clock = build_manual_clock(0).expect("zero is accepted");
    assert_eq!(format!("{clock:?}"), "ManualClock(0)");

    let max = build_manual_clock(32_503_680_000_000).expect("the maximum is accepted");
    clock_advance(&max, i64::MAX).expect_err("the addition wraps");
    assert_eq!(max.now().expect("unchanged").unix_ms, 32_503_680_000_000);
}
#[test]
fn every_testkit_error_maps_to_the_bug_kind() {
    assert_eq!(kind_of(&testkit::Error::Pending), ErrorKind::Bug);
    assert_eq!(kind_of(&testkit::Error::InputPrefix), ErrorKind::Bug);
    assert_eq!(kind_of(&testkit::Error::InputPageCap { page_cap: 0 }), ErrorKind::Bug);
}
#[test]
fn the_standard_quota_shape_is_finite() {
    assert!(matches!(common::standard_quota(), QuotaState::Finite { .. }));
}
#[test]
fn drifting_ensure_ids_report_an_id_failure() {
    let report = run_with(Quirk::EnsureDrift);
    assert_failed(&report, "ensure_data", "id");
    let row = report.rows.iter().find(|row| row.case == "ensure_data").unwrap();
    assert_eq!(row.expected, Token::Equal);
    assert_eq!(row.actual, Token::Differ);

    assert_failed(&report, "ensure_vault", "id");
    assert_failed(&report, "ensure_recovery", "id");
    assert_failed(&report, "upload_empty", "skipped_dependency");
}
#[test]
fn an_ensure_matching_another_kind_reports_an_id_failure() {
    let report = run_with(Quirk::EnsureSameId);

    let row = report.rows.iter().find(|row| row.case == "ensure_data").unwrap();
    assert_eq!(row.outcome, Outcome::Passed, "{row:?}");
    assert_failed(&report, "ensure_vault", "id");
    assert_failed(&report, "ensure_recovery", "id");
}
#[test]
fn an_alignment_of_zero_reports_the_capabilities_code() {
    let report = run_with(Quirk::CapabilitiesZero);
    assert_failed(&report, "capabilities", "code");
    let row = report.rows.iter().find(|row| row.case == "capabilities").unwrap();
    assert_eq!(row.actual, Token::Code("provider.capabilities.alignment"));
}
#[test]
fn a_fabricated_find_result_reports_hidden_missing_id_and_cleanup() {
    let report = run_with(Quirk::FindFabricates);
    assert_failed(&report, "upload_empty", "hidden");
    assert_failed(&report, "upload_hidden", "hidden");
    assert_failed(&report, "resume_bad_offset", "context");
    assert_failed(&report, "list_pages", "missing_id");
    assert_failed(&report, "cancel_send", "hidden");
    assert_failed(&report, "cleanup", "cleanup");
}
