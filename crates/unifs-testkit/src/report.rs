//! The report of one suite run (specs/unifs-testkit.md §5.3, §6.2).

/// Outcome of one case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The case's required result held.
    Passed,
    /// The case failed, or ran as a skipped dependency.
    Failed,
}

/// Expected and actual comparison tokens (spec §5.3). They are never raw bytes,
/// credential text, or token text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    /// An operation was expected to succeed, or the value is exactly the known answer.
    Ok,
    /// One stable provider code.
    Code(&'static str),
    /// A value comparison was expected to be equal.
    Equal,
    /// A value comparison found a difference.
    Differ,
}

/// One case's row: name, outcome, detail token, and the expected/actual tokens
/// (spec §5.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseRow {
    /// The case name, fixed for v1 (spec §5.4).
    pub case: &'static str,
    /// Whether the case passed.
    pub outcome: Outcome,
    /// The detail token from section 6.2, or `ok` or `skipped_dependency`.
    pub detail: &'static str,
    /// The expected comparison token.
    pub expected: Token,
    /// The actual comparison token.
    pub actual: Token,
}

impl CaseRow {
    /// The row of a case whose required result held (spec §6.2).
    pub(crate) fn passed(case: &'static str) -> Self {
        Self {
            case,
            outcome: Outcome::Passed,
            detail: "ok",
            expected: Token::Ok,
            actual: Token::Ok,
        }
    }

    /// The row of a case whose check failed (spec §6.2).
    pub(crate) fn failed(
        case: &'static str,
        detail: &'static str,
        expected: Token,
        actual: Token,
    ) -> Self {
        Self { case, outcome: Outcome::Failed, detail, expected, actual }
    }

    /// The row of a case whose required earlier case did not pass (spec §6.2).
    pub(crate) fn skipped(case: &'static str) -> Self {
        Self {
            case,
            outcome: Outcome::Failed,
            detail: "skipped_dependency",
            expected: Token::Ok,
            actual: Token::Ok,
        }
    }
}

/// The 26 rows of one run, in section 6.2 order (spec §4.3).
#[derive(Clone, Debug)]
pub struct ContractReport {
    /// One row per case, in section 6.2 order.
    pub rows: Vec<CaseRow>,
}
