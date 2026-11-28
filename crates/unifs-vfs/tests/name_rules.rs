#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod fixtures;

use fixtures::pairs;
use unifs_vfs::{validate_node_name, Error};

const NAME_RULES: &str = include_str!("fixtures/name_rules.txt");

#[test]
fn name_rule_fixture_rows_match_the_shared_rule() {
    let rows = pairs(NAME_RULES);
    assert!(!rows.is_empty());
    for (expectation, name) in rows {
        let result = validate_node_name(&name);
        match expectation.as_str() {
            "ok" => assert!(result.is_ok(), "expected accepted name of length {}", name.len()),
            "err" => assert_eq!(result, Err(Error::InvalidName)),
            other => panic!("unknown expectation {other}"),
        }
    }
}

#[test]
fn empty_name_is_rejected() {
    assert_eq!(validate_node_name(""), Err(Error::InvalidName));
}

#[test]
fn one_scalar_name_is_accepted() {
    assert!(validate_node_name("a").is_ok());
}

#[test]
fn dot_names_are_rejected() {
    assert_eq!(validate_node_name("."), Err(Error::InvalidName));
    assert_eq!(validate_node_name(".."), Err(Error::InvalidName));
}

#[test]
fn decomposed_text_is_rejected_and_nfc_text_is_accepted() {
    assert_eq!(validate_node_name("e\u{0301}"), Err(Error::InvalidName));
    assert!(validate_node_name("\u{00e9}").is_ok());
}

#[test]
fn separators_nul_and_controls_are_rejected() {
    assert_eq!(validate_node_name("a/b"), Err(Error::InvalidName));
    assert_eq!(validate_node_name("a\\b"), Err(Error::InvalidName));
    assert_eq!(validate_node_name("a\0b"), Err(Error::InvalidName));
    assert_eq!(validate_node_name("a\tb"), Err(Error::InvalidName));
}
