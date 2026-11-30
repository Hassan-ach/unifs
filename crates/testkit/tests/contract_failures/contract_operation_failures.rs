use super::*;

#[test]
fn one_failing_operation_reports_code_rows_where_its_case_runs() {
    let cases: &[(Op, u64, &str, &str, &str)] = &[
        (Op::EnsureLocation, 1, "identify", "ensure_data", "code"),
        (Op::BeginUpload, 1, "identify", "upload_empty", "code"),
        (Op::BeginUpload, 2, "upload_empty", "upload_short", "code"),
        (Op::SendPiece, 1, "identify", "upload_short", "code"),
        (Op::SendPiece, 2, "upload_short", "upload_hidden", "code"),
        (Op::SendPiece, 6, "upload_short", "finish_incomplete", "code"),
        (Op::Finish, 1, "identify", "upload_empty", "code"),
        (Op::Finish, 2, "upload_empty", "upload_short", "code"),
        (Op::Stat, 1, "identify", "upload_empty", "code"),
        (Op::Stat, 2, "upload_empty", "upload_short", "code"),
        (Op::ResumeUpload, 2, "upload_empty", "resume_partial", "code"),
        (Op::ConfirmedOffset, 1, "identify", "resume_partial", "code"),
        (Op::ConfirmedOffset, 2, "upload_empty", "resume_partial", "code"),
        (Op::OpenDownload, 2, "upload_short", "download_full", "code"),
        (Op::ReadChunk, 3, "upload_short", "download_full", "code"),
        (Op::FindByName, 1, "identify", "upload_empty", "code"),
        (Op::FindByName, 3, "upload_empty", "find_duplicates", "code"),
        (Op::ListPage, 1, "identify", "list_pages", "code"),
        (Op::ListPage, 2, "upload_empty", "list_pages", "code"),
        (Op::DeleteObject, 1, "identify", "delete_one", "code"),
        (Op::DeleteObject, 2, "delete_one", "delete_missing", "code"),
    ];
    for (op, from, healthy, target, detail) in cases {
        let report = run_failing(*op, *from);
        let passed = report
            .rows
            .iter()
            .find(|row| row.case == *healthy)
            .unwrap_or_else(|| panic!("case {healthy} is in the report"));
        assert_eq!(passed.outcome, Outcome::Passed, "{op:?} from {from}: {passed:?}");
        assert_failed(&report, target, detail);
        let row = report.rows.iter().find(|row| row.case == *target).unwrap();
        assert_eq!(row.actual, Token::Code("provider.transient"), "{op:?} from {from}: {row:?}");
    }
}
