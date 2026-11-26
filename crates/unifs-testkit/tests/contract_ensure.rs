#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §6.2 cases 5–7: two ensures per managed kind return one id, and the
//! Data, Vault, and Recovery ids differ from each other.

mod common;

use unifs_testkit::{Outcome, Token};

#[test]
fn both_ensures_of_each_kind_return_one_id_and_the_ids_differ() {
    let (factory, host, account) = common::connect(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    assert!(host.open_url_calls() == 0);
    let cases = ["ensure_data", "ensure_vault", "ensure_recovery"];
    for (index, name) in cases.iter().enumerate() {
        let row = &report.rows[4 + index];
        assert_eq!(row.case, *name, "case {index} of 5–7 is {name} in section 6.2 order");
        assert_eq!(row.outcome, Outcome::Passed, "case {name} passes on the mock");
        assert_eq!(row.detail, "ok");
        assert_eq!(row.expected, Token::Ok);
        assert_eq!(row.actual, Token::Ok);
    }
}
