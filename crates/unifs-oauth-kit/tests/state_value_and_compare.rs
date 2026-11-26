//! Tests for specs/unifs-oauth-kit.md §11 micro-feature 6
//! (state_value_and_compare, §4.2, §5.1).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use proptest::prelude::*;
use unifs_oauth_kit::{generate_state, states_match};
use unifs_support::Error as SupportError;
use unifs_support::Rng;

/// Fills every byte with one constant (§12).
struct ConstantRng(u8);

impl Rng for ConstantRng {
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), SupportError> {
        dest.fill(self.0);
        Ok(())
    }
}

/// State is 43 base64url characters from 32 random bytes (§5.1).
#[test]
fn state_is_forty_three_base64url_characters() {
    let state = generate_state(&mut ConstantRng(0x3C)).unwrap();
    assert_eq!(state.len(), 43);
    assert!(state.bytes().iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-' || *c == b'_'));
}

/// Equal values match (§4.2).
#[test]
fn equal_states_match() {
    let state = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    assert!(states_match(state, state));
}

/// A single flipped bit does not match (§4.2).
#[test]
fn single_flipped_bit_does_not_match() {
    let expected = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    let received = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXkX";
    let _ = received;
    let flipped = {
        let mut bytes = expected.as_bytes().to_vec();
        if let Some(first) = bytes.first_mut() {
            *first ^= 0x01;
        }
        String::from_utf8(bytes).unwrap_or_default()
    };
    assert!(!states_match(expected, &flipped));
}

/// A shorter value does not match (§4.2).
#[test]
fn shorter_value_does_not_match() {
    assert!(!states_match(&"A".repeat(43), &"A".repeat(42)));
}

/// A longer value does not match (§4.2).
#[test]
fn longer_value_does_not_match() {
    assert!(!states_match(&"A".repeat(43), &"A".repeat(44)));
}

/// Empty values do not match (§4.2).
#[test]
fn empty_values_do_not_match() {
    assert!(!states_match("", ""));
}

// Property: match is symmetric and reflexive (§11 item 6).
proptest! {
    #[test]
    fn match_is_symmetric_and_reflexive(
        text in "[A-Za-z0-9_-]{1,64}",
    ) {
        prop_assert!(states_match(&text, &text));
        let same_length_other = if text.len() > 1 {
            let mut bytes = text.clone().into_bytes();
            if let Some(first) = bytes.first_mut() {
                *first = if *first == b'A' { b'B' } else { b'A' };
            }
            String::from_utf8(bytes).ok()
        } else {
            None
        };
        if let Some(other) = same_length_other {
            prop_assert_eq!(states_match(&text, &other), states_match(&other, &text));
        }
    }
}
