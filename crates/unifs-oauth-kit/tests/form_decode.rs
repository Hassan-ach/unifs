#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;

use unifs_oauth_kit::decode_form_component;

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

#[test]
fn plus_is_space_and_percent_twenty_is_space() {
    assert_eq!(decode_form_component("a+b%20c").unwrap(), "a b c");
}

#[test]
fn percent_2f_gives_slash() {
    assert_eq!(decode_form_component("%2F").unwrap(), "/");
}

#[test]
fn truncated_escape_is_malformed() {
    assert!(decode_form_component("%4").is_err());
}

#[test]
fn non_hex_escape_is_malformed() {
    assert!(decode_form_component("%G1").is_err());
}

#[test]
fn non_utf8_bytes_are_malformed() {
    assert!(decode_form_component("%FF").is_err());
}

#[test]
fn plus_is_space_in_names_and_values() {
    assert_eq!(decode_form_component("my+state").unwrap(), "my state");
    assert_eq!(decode_form_component("%2B").unwrap(), "+");
}

#[test]
fn empty_component_is_empty_value() {
    assert_eq!(decode_form_component("").unwrap(), "");
}

#[test]
fn plain_text_round_trips() {
    assert_eq!(
        decode_form_component("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").unwrap(),
        "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"
    );
}

#[test]
fn lone_percent_is_malformed() {
    assert!(decode_form_component("100%").is_err());
}

#[test]
fn utf8_multibyte_decodes() {
    assert_eq!(decode_form_component("%C3%A9").unwrap(), "é");
}
