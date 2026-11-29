#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Passed,

    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    Ok,

    Code(&'static str),

    Equal,

    Differ,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseRow {
    pub case: &'static str,

    pub outcome: Outcome,

    pub detail: &'static str,

    pub expected: Token,

    pub actual: Token,
}

impl CaseRow {
    pub(crate) fn passed(case: &'static str) -> Self {
        Self {
            case,
            outcome: Outcome::Passed,
            detail: "ok",
            expected: Token::Ok,
            actual: Token::Ok,
        }
    }

    pub(crate) fn failed(
        case: &'static str,
        detail: &'static str,
        expected: Token,
        actual: Token,
    ) -> Self {
        Self { case, outcome: Outcome::Failed, detail, expected, actual }
    }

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

#[derive(Clone, Debug)]
pub struct ContractReport {
    pub rows: Vec<CaseRow>,
}
