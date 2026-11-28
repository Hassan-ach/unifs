#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use proptest::prelude::*;
use unifs_provider_gdrive::{parse_308_range, q_escape_literal};

proptest! {
    #[test]
    fn a_range_confirms_one_past_the_last_byte(last in 0_u64..u64::MAX) {
        let header = format!("bytes=0-{last}");
        prop_assert_eq!(parse_308_range(Some(&header), last.saturating_add(1)), Ok(last + 1));
    }

    #[test]
    fn a_q_literal_round_trips_through_its_escapes(text in any::<String>()) {
        let literal = q_escape_literal(&text);
        prop_assert!(literal.starts_with('\''));
        prop_assert!(literal.ends_with('\''));
        prop_assert_eq!(unescape_literal(&literal), text);
    }
}

fn unescape_literal(literal: &str) -> String {
    let inner = literal
        .strip_prefix('\'')
        .and_then(|text| text.strip_suffix('\''))
        .expect("the literal is quoted");
    let mut output = String::new();
    let mut characters = inner.chars();
    while let Some(character) = characters.next() {
        if character == '\\' {
            if let Some(escaped) = characters.next() {
                output.push(escaped);
            }
        } else {
            output.push(character);
        }
    }
    output
}
