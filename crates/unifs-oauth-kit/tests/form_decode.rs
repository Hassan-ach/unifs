//! Known-answer tests for specs/unifs-oauth-kit.md §11 micro-feature 8
//! (form_decode, §5.5, §5.6).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;

use unifs_oauth_kit::decode_form_component;

/// The §12 fixture holds one row per micro-feature 8 case (§11 item 8).
#[test]
fn fixture_cases() {
    let text = fs::read_to_string("tests/fixtures/form_decode.txt").unwrap();
    let mut rows = 0;
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (input, expected) = line.split_once('|').unwrap();
        if expected == "!malformed" {
            assert!(decode_form_component(input).is_err(), "input {input:?}");
        } else {
            assert_eq!(decode_form_component(input).unwrap(), expected, "input {input:?}");
        }
        rows += 1;
    }
    assert_eq!(rows, 11, "the fixture must hold every micro-feature 8 case");
}

/// `a+b%20c` gives `a b c` (§12 fixture).
#[test]
fn plus_is_space_and_percent_twenty_is_space() {
    assert_eq!(decode_form_component("a+b%20c").unwrap(), "a b c");
}

/// `%2F` gives `/` (§12 fixture).
#[test]
fn percent_2f_gives_slash() {
    assert_eq!(decode_form_component("%2F").unwrap(), "/");
}

/// A `%` not followed by two hexadecimal digits is malformed (§5.6).
#[test]
fn truncated_escape_is_malformed() {
    assert!(decode_form_component("%4").is_err());
}

/// `%G1` is malformed: `G` is not a hexadecimal digit (§5.6).
#[test]
fn non_hex_escape_is_malformed() {
    assert!(decode_form_component("%G1").is_err());
}

/// Decoded bytes `%FF` are malformed: not valid UTF-8 (§5.6).
#[test]
fn non_utf8_bytes_are_malformed() {
    assert!(decode_form_component("%FF").is_err());
}

/// A `+` is a space in names and values alike (§5.6); decoding is applied
/// before comparison (§5.5).
#[test]
fn plus_is_space_in_names_and_values() {
    assert_eq!(decode_form_component("my+state").unwrap(), "my state");
    assert_eq!(decode_form_component("%2B").unwrap(), "+");
}

/// An empty component decodes to an empty value (§5.5: a parameter without
/// `=` has an empty value).
#[test]
fn empty_component_is_empty_value() {
    assert_eq!(decode_form_component("").unwrap(), "");
}

/// Plain ASCII passes through unchanged.
#[test]
fn plain_text_round_trips() {
    assert_eq!(
        decode_form_component("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").unwrap(),
        "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"
    );
}

/// A literal percent sign not starting an escape is malformed (§5.6).
#[test]
fn lone_percent_is_malformed() {
    assert!(decode_form_component("100%").is_err());
}

/// Every two-hex-digit byte decodes; valid UTF-8 survives (§5.6).
#[test]
fn utf8_multibyte_decodes() {
    // "é" is U+00E9 = %C3%A9 in UTF-8.
    assert_eq!(decode_form_component("%C3%A9").unwrap(), "é");
}
