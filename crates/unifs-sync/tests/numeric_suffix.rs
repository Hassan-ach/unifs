#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeSet;
use std::fs;

use unifs_sync::{next_free_name, suffixed_name};
use unifs_types::ErrorKind;

fn fixture_rows() -> Vec<(String, u32, String)> {
    let path = format!("{}/tests/fixtures/suffixes.txt", env!("CARGO_MANIFEST_DIR"));
    let text = fs::read_to_string(path).expect("suffix fixture");
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let mut parts = line.split('\t');
            let name = parts.next().expect("name").to_owned();
            let ordinal = parts.next().expect("ordinal").parse().expect("ordinal number");
            let expected = parts.next().expect("expected").to_owned();
            (name, ordinal, expected)
        })
        .collect()
}

#[test]
fn fixture_suffixes_match_the_rule() {
    for (name, ordinal, expected) in fixture_rows() {
        assert_eq!(suffixed_name(&name, ordinal).unwrap(), expected, "{name} {ordinal}");
    }
}

#[test]
fn the_first_suffix_is_two() {
    assert_eq!(suffixed_name("photo.jpg", 2).unwrap(), "photo (2).jpg");
    assert_eq!(suffixed_name("photo.jpg", 3).unwrap(), "photo (3).jpg");
}

#[test]
fn a_name_without_an_extension_gets_a_trailing_suffix() {
    assert_eq!(suffixed_name("notes", 2).unwrap(), "notes (2)");
}

#[test]
fn only_the_last_extension_is_preserved() {
    assert_eq!(suffixed_name("archive.tar.gz", 2).unwrap(), "archive.tar (2).gz");
}

#[test]
fn a_leading_dot_is_not_an_extension() {
    assert_eq!(suffixed_name(".bashrc", 2).unwrap(), ".bashrc (2)");
}

#[test]
fn a_trailing_dot_is_not_an_extension() {
    assert_eq!(suffixed_name("name.", 2).unwrap(), "name. (2)");
}

#[test]
fn next_free_name_skips_names_already_taken() {
    let taken: BTreeSet<String> =
        ["photo (2).jpg".to_owned(), "photo (3).jpg".to_owned()].into_iter().collect();
    let chosen = next_free_name("photo.jpg", |candidate| taken.contains(candidate)).unwrap();
    assert_eq!(chosen, "photo (4).jpg");
}

#[test]
fn next_free_name_returns_two_when_nothing_is_taken() {
    let chosen = next_free_name("photo.jpg", |_| false).unwrap();
    assert_eq!(chosen, "photo (2).jpg");
}

#[test]
fn an_ordinal_below_two_is_rejected() {
    let error = suffixed_name("photo.jpg", 1).unwrap_err();
    assert_eq!(error.code(), "sync.rebase.suffix_exhausted");
    assert_eq!(error.stable_kind(), ErrorKind::Bug);
}

#[test]
fn a_suffixed_name_beyond_the_scalar_bound_is_rejected() {
    let name = "a".repeat(255);
    let error = suffixed_name(&name, 2).unwrap_err();
    assert_eq!(error.code(), "sync.rebase.name_too_long");
    assert_eq!(error.stable_kind(), ErrorKind::Integrity);
}

#[test]
fn the_scalar_bound_counts_unicode_scalars_not_bytes() {
    let name = "\u{e9}".repeat(250);
    assert!(suffixed_name(&name, 2).is_ok());
    let longer = "\u{e9}".repeat(252);
    assert_eq!(suffixed_name(&longer, 2).unwrap_err().code(), "sync.rebase.name_too_long");
}
